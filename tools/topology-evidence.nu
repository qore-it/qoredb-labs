#!/usr/bin/env nu
use std assert
use topology-packing.nu verify-pages
use topology-recovery.nu verify-recovery

def checked [args:list<string> expected:int = 0] {
    let r = (^timeout -k 5s 900s ...$args | complete)
    assert ($r.exit_code == $expected) $"($args.0): ($r.exit_code) ($r.stderr)"
    $r.stdout
}

def digest [file:path] {open --raw $file | hash sha256}

def stage [data:path name:string] {open --raw ($data | path join $"($name).out") | from json}

def access [data:path out:path bins:path] {
    let result = checked [($bins | path join topology-access) ($out | path join access)]
    assert ($result == (open --raw ($data | path join access.out))) "changed point certificates"
    let report = $result | from json
    assert (($report.rows | get layout) == [Pair4 Scalar8 Array8] and not $report.qualification_evidence)
    $report.rows | each {|r|
        let plan = $data | path join access $"($r.layout).json"
        let detail = $data | path join access $"($r.layout).report.json"
        let status = if $r.layout == "Pair4" {0} else {3}
        assert ($r.plan == (digest $plan) and $r.report == (digest $detail))
        let cli = checked [($bins | path join qoredb-goals) read-space --plan $plan --json] $status
        assert (($cli | from json) == (open $detail))
        let prices = $r.counts | get points | flatten
        let cost = match $r.layout {Pair4 => 2, Scalar8 => 5, Array8 => 6}
        assert (($prices | uniq | sort) == [1 $cost])
        if $status == 3 {
            assert ($r.bases == 56 and $r.direct == 1680 and $r.degraded == 560 and $r.ambiguous_groups == 6)
        } else {
            assert ($r.bases == 6 and $r.direct == 6 and $r.degraded == 6 and $r.ambiguous_groups == 0)
        }
        $r | reject counts | insert max_packets $cost
    }
}

def physical [files:record cert:record] {
    let checks = ($files.rows | group-by layout --to-table | each {|g|
        let c = $cert.rows | where layout == $g.layout | get 0
        let is_array = $g.layout == "Array8"
        let keys = $g.items | each {|r|
            assert ($r.lost in 0..7 and $r.skip in 0..7 and $r.lost != $r.skip)
            let mask = (1 bit-shl $r.lost) + (1 bit-shl $r.skip)
            let expected = ($c.counts | where missing == $mask | get 0.points)
            assert ($expected == $r.points and ($expected | length) == 80) "nonminimal point path"
            assert (($r.reads | length) == 8 and ($r.runs | length) == 8)
            assert (($r.reads | get $r.lost) == 0 and ($r.reads | get $r.skip) == 0)
            let order = if $is_array { [0 0 8 8 8 8 8 8] } else { [0 0 0 16 16 16 16 16] }
            assert (($r.reads | sort) == $order) "wrong transfer"
            for h in 0..7 {
                let k = ($r.reads | get $h)
                let runs = if $k == 0 {0} else if $is_array {8 bit-shr ($r.lost // 2)} else {1}
                assert (($r.runs | get $h) == $runs) "wrong seek count"
            }
            $r.lost * 8 + $r.skip
        }
        assert (($keys | uniq | length) == 56 and ($keys | length) == 56)
        let runs = $g.items | each {|r| $r.runs | math sum}
        {
            name:$g.layout repairs:($g.items | length)
            packets:($g.items | get reads | flatten | math sum)
            points:($g.items | get points | flatten | length)
            point_packets:($g.items | get points | flatten | math sum)
            min_runs:($runs | math min) max_runs:($runs | math max) total_runs:($runs | math sum)
        }
    })
    assert (($checks | get name | sort) == [Array8 Scalar8])
    $checks | sort-by name
}

def main [data:path out:path --bins:path = "target/release" --recorded] {
    assert (not ($out | path exists)) "fresh output required"
    let spec = open docs/research/topology-plan.json
    let protocol = open --raw docs/research/topology-protocol.md
    let ph = digest docs/research/topology-plan.json
    let mix = $data | path join mix.json
    let repair = $data | path join repair.json
    let samples = $data | path join pages.out
    let cost = $data | path join cost.out
    let ledger = $data | path join ledger.ndjson
    assert ($protocol | str contains $ph)
    assert ((digest $mix) == $spec.mix_sha256 and $spec.mix_sha256 == (open docs/research/mix-017.json).evidence_sha256)
    assert ((digest $repair) == $spec.repair_sha256 and $spec.repair_sha256 == (open docs/research/repair-018.json).evidence_sha256)
    for s in [pages files access cost] {
        let value = stage $data $s
        assert ($value.schema == $"qoredb-topology/($s)/v1" and $value.plan_sha256 == $ph and not $value.qualification_evidence)
    }
    let input = stage $data pages
    let fio = stage $data files
    let profile = stage $data cost
    assert ($input.protocol_sha256 == ($protocol | hash sha256) and $fio.protocol_sha256 == $input.protocol_sha256)
    assert ((open ($data | path join physical files.json)) == $fio)
    let coupons = verify-pages $input $spec ($data | path join stored)
    let work = physical $fio (stage $data access)
    let recovery = verify-recovery $fio
    mkdir $out
    let certificates = access $data $out $bins
    let audit = (checked [($bins | path join topology-audit) $mix $repair $samples $ledger $cost] | from json)
    assert ($audit.rows == 18432 and $audit.ledger_sha256 == (digest $ledger) and not $audit.qualification_evidence)
    let table = checked [($bins | path join topology-table) $ledger $cost] | from json
    assert ($table.ledger_sha256 == $audit.ledger_sha256 and ($table.rows | length) == 480)
    let packet = ({
        schema:"qoredb-topology/evidence/v1" qualification_evidence:false
        plan_sha256:($protocol | hash sha256) profile_sha256:$ph profile:$spec
        pages_sha256:(digest $samples) files_sha256:(digest ($data | path join files.out))
        access_sha256:(digest ($data | path join access.out)) cost_sha256:(digest $cost)
        cert:$certificates work:$work pages:$coupons audit:$audit recovery:$recovery
        bodies:$profile.bodies oracle:$profile.oracle results:$table.rows
    } | to json -r)
    let sha = $packet | hash sha256
    if $recorded {
        let decision = open docs/research/topology-019.json
        assert ($decision.change.plan_sha256 == ($protocol | hash sha256) and $decision.evidence_sha256 == $sha) "record changed"
    }
    $packet | save --raw ($out | path join packet.json)
    $table.rows | to tsv | save --raw ($out | path join deployment.tsv)
    $profile.oracle | to tsv | save --raw ($out | path join four.tsv)
    $coupons | to tsv | save --raw ($out | path join pages.tsv)
    {sha256:$sha rows:$audit.rows access:($certificates | get checked | math sum) points:($work | get points | math sum)} | to json -r
}
