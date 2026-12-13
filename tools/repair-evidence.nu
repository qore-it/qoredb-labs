#!/usr/bin/env nu
use std assert
use repair-rates.nu verify-rates
use repair-bound.nu verify-bound

def digest [file:path] {open --raw $file | hash sha256}

def replay [bin:path ...args:string] {
    let r = (^timeout -k 5s 300s $bin ...$args | complete)
    assert ($r.exit_code == 0) $r.stderr
    $r.stdout
}

def provision [n:int] {($n * 5 + 3) // 4}

def endpoints [rows:table] {
    $rows | each {|r|
        let reserve = $r.target_write - $r.restore
        let both = $r.steady_write - $r.spare_write - 2 * $reserve
        let a = $both // 2
        let b = $both - $a
        assert ($a + $b + $reserve + $r.target_write + $r.spare_write == $r.write)
        let all_read = ($r.helper_read | math sum) + $r.spare_read + $r.audit_owner
        assert ($all_read in [$r.read ($r.read + 1)])
        {
            id:$r.id pb:$r.pb code:$r.code slow_pct:$r.slow_pct reuse_pct:$r.reuse_pct
            read_a:$r.helper_read.0 read_b:$r.helper_read.1 read_reserve:$r.helper_read.2
            write_a:$a write_b:$b write_reserve:$reserve
            link_a:$r.link.0 link_b:$r.link.1 link_reserve:$r.link.2
            spare_read:$r.spare_read spare_write:$r.spare_write
            target_read:$r.audit_owner target_write:$r.target_write target_ingress:$r.ingress
        }
    }
}

def analyze [rows:table codes:table] {
    $rows | group-by pb code slow_pct reuse_pct --to-table | each {|g|
        let v = $g.items
        let code = ($codes | where layout == $g.code | get 0)
        let penalty = 200000000 * ($code.miss.1 - 1)
        let cap = $g.pb * 4000000000
        assert (($v | length) == 192 and ($v | where timing | length) == 87)
        let eligible = $v | where timing and endpoints
        let random = ($eligible | where {|r| $r.read + $r.write + $penalty <= $cap})
        {
            pb:$g.pb code:$g.code slow_pct:$g.slow_pct reuse_pct:$g.reuse_pct
            steady:($v | where {|r| $r.steady_read + $r.steady_write <= $cap} | length)
            directional:($v | where directional | length)
            shared:($v | where shared | length)
            endpoints:($v | where endpoints | length)
            endpoint_shared:($v | where endpoints and shared | length)
            endpoint_credit:($v | where credited_endpoints and credited_shared | length)
            joint_directional:($eligible | where directional | length)
            joint:($eligible | where shared | length)
            joint_credit:($v | where timing and credited_endpoints and credited_shared | length)
            miss_extra_bps:$penalty joint_miss:($random | length)
            peak_stored:($v | get stored | math max)
            peak_link:(provision ($v | get link | flatten | math max))
            peak_source:(provision ($v | get helper_read | flatten | math max))
            peak_ingress:(provision ($v | get ingress | math max))
            peak_target:(provision ($v | get target_write | math max))
            peak_read:(provision ($v | get read | math max))
            peak_write:(provision ($v | get write | math max))
            peak_shared:(provision ($v | each {|x| $x.read + $x.write} | math max))
        }
    }
}

def main [data:path out:path --bins:path = "target/release" --recorded] {
    assert (not ($out | path exists)) "use a fresh output directory"
    let profile = open docs/research/repair-plan.json
    let protocol = open --raw docs/research/repair-protocol.md
    let follow = digest docs/research/repair-cut.md
    let ph = digest docs/research/repair-plan.json
    assert ($protocol | str contains $ph)
    let mix = $data | path join mix.json
    let rates = $data | path join rates.out
    let cut = $data | path join cut.out
    let files = $data | path join physical files.json
    assert ((digest $mix) == $profile.mix_sha256 and $profile.mix_sha256 == (open docs/research/mix-017.json).evidence_sha256)
    for pair in [[name path]; [repair-cost $rates] [repair-cut $cut]] {
        let regenerated = replay ($bins | path join $pair.name) $mix
        assert ($regenerated == (open --raw $pair.path)) $"changed ($pair.name) output"
    }
    let ledger = verify-rates $mix $rates
    let floors = verify-bound $mix $rates $cut
    let sketch = replay nu tools/repair-horizon.nu $mix
    assert ($sketch == (open --raw ($data | path join horizon.out))) "changed planning sensitivity"
    let rows = open --raw $rates | from json | get rows
    assert ($ledger.rows == 11520 and ($floors | length) == 12)
    mkdir $out
    let reviewed = (replay ($bins | path join repair-study) review $files ($out | path join check) | from json)
    assert ($reviewed.files_sha256 == (digest $files) and $reviewed.cases == 240 and $reviewed.steps == 2880)
    let frontier = (open $files | get codes)
    let result = analyze $rows $reviewed.codes
    let endpoint_costs = endpoints $rows | to tsv
    let packet = ({
        schema:"qoredb-repair/evidence/v1" qualification_evidence:false
        plan_sha256:($protocol | hash sha256) profile_sha256:$ph extension_sha256:$follow profile:$profile
        costs_sha256:(digest $rates) bounds_sha256:(digest $cut)
        endpoints_sha256:($endpoint_costs | hash sha256)
        planning:($sketch | from json)
        audit:$ledger frontier:$frontier recovery:$reviewed bounds:$floors results:$result
    } | to json -r)
    let sha = $packet | hash sha256
    if $recorded {
        let note = open docs/research/repair-018.json
        assert ($note.evidence_sha256 == $sha and $note.change.plan_sha256 == ($protocol | hash sha256)) "recorded evidence changed"
    }
    $packet | save --raw ($out | path join packet.json)
    $result | to tsv | save --raw ($out | path join resources.tsv)
    $floors | to tsv | save --raw ($out | path join bounds.tsv)
    $endpoint_costs | save --raw ($out | path join endpoints.tsv)
    {sha256:$sha cases:$reviewed.cases steps:$reviewed.steps resources:$ledger.rows} | to json -r
}
