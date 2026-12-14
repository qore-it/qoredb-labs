#!/usr/bin/env nu
use std assert
use edge-cover.nu [covers]
use edge-prices.nu [prices]
use edge-joint.nu joint
use edge-physical.nu records
use edge-diagnostics.nu diagnostics

def sha [p:path] {open --raw $p | hash sha256}
def stage [d:path name:string] {open --raw ($d | path join $"($name).out") | from json}

def binding [d:path] {
    let root = sha ($d | path join hierarchy.sha256)
    assert ($root == 'afbcc83d81059cb6e96632f1940315cd903a4fad68541af26b0813a9e8d87cba')
    for list in [hierarchy.sha256 diagnostic.sha256 frozen.sha256] {
        let entries = open --raw ($d | path join $list) | lines | parse '{hash}  {name}'
        for item in $entries {
            assert ((sha ($d | path join $item.name)) == $item.hash) $"changed bound file ($item.name)"
        }
    }
    let docs = [[name file]; [plan profile.frozen.json] [protocol protocol.frozen.md] [cost cost.frozen.md]
        [direct direct.frozen.md] [canopy canopy.frozen.md]] | each {|item|
        let hash = sha ($d | path join $item.file)
        let ext = ($item.file | path parse).extension
        assert ((sha $"docs/research/edge-($item.name).($ext)") == $hash)
        {name:$item.name hash:$hash}
    } | transpose -ird
    let spec = open docs/research/edge-plan.json
    let prior = stage $d first-23
    assert (($prior | length) == 23 and $prior.22.note == (open docs/research/splice-022.json))
    assert ($prior.22.note.evidence_sha256 == $spec.splice_sha256)
    for input in [[name file];[splice splice.json] [mix mix.json] [ledger ledger.ndjson] [cost cost.out] [schedule schedule.out]] {
        assert ((sha ($d | path join $input.file)) == ($spec | get $"($input.name)_sha256"))
    }
    let admission = open ($d | path join admission.nuon)
    assert ($admission.previous == $prior.22.run_id and $admission.verified.verified)
    {profile:$spec plans:$docs root:$root observation:$prior.22.run_id}
}

def challenge [data:path name:string args:list<string>] {
    let r = (^timeout -k 10s 1800s ...$args | complete)
    assert ($r.exit_code == 0) $"($name): ($r.stderr)"
    assert (($r.stdout | hash sha256) == (sha ($data | path join $"($name).out"))) $"changed evidence ($name)"
}

def audit [d:path bin:path] {
    let t = $bin | path join edge-study
    let r = $bin | path join edge-repair
    let p = $bin | path join splice-cost
    let jobs = [
        [name cmd];
        [verified [$t verify $d ($d | path join physical)]]
        [verified-repair [$r verify $d ($d | path join repair)]]
        [audit-direct [$r audit-direct $d ($d | path join direct)]]
        [verified-canopy [($bin | path join edge-canopy) verify $d ($d | path join canopy)]]
        [price [$p edge $d]]
        [direct-price [$p direct $d]]
        [canopy-price [$p canopy $d]]
        [joint [($bin | path join edge-join) $d]]
    ]
    let checked = $jobs | par-each --threads 4 --keep-order {|job|
        challenge $d $job.name $job.cmd
        $job.name
    }
    assert ($checked == $jobs.name)
    for name in [verified verified-repair audit-direct] {assert (stage $d $name).ok}
    assert ((sha ($d | path join canopy.out)) == (sha ($d | path join verified-canopy.out)))
    let tests = stage $d mutations
    assert (($tests.checks | uniq | length) == 33 and ($tests.structural | uniq | length) == 16)
    assert ($tests.no_clobber == 4 and $tests.rejected == 53)
    {stages:$checked negative:$tests}
}

def main [data:path out:path --bins:path = 'target/release' --recorded] {
    let d = $data | path expand
    let b = $bins | path expand
    assert (not ($out | path exists)) 'fresh output required'
    let header = binding $d
    let checks = audit $d $b
    let layout = covers $d
    let views = records $d
    let bill = prices $d
    assert ($layout.ok and $bill.ok and $bill.prior.ok)
    let matched = joint $d
    let audit = diagnostics $d
    let stages = [covers physical verified repair verified-repair price direct audit-direct direct-price joint
        canopy verified-canopy canopy-price mutations]
    let roots = $stages | each {|name|{name:$name hash:(sha ($d | path join $"($name).out"))}} | transpose -ird
    let packet = ({
        schema:'qoredb-edge/evidence/v1' qualification_evidence:false plan_sha256:$header.plans.protocol
        input:$header roots:$roots checks:$checks covers:$layout physical:$views prices:$bill
        joins:$matched diagnostics:$audit
    } | to json -r)
    let digest = $packet | hash sha256
    if $recorded {
        let decision = open docs/research/edge-023.json
        assert ($decision.evidence_sha256 == $digest and $decision.task == $header.profile.task)
        assert ($decision.change.plan_sha256 == $header.plans.protocol)
    }
    mkdir $out
    $views.cases | to tsv | save --raw ($out | path join records.tsv)
    $audit.canopy.frontiers | to tsv | save --raw ($out | path join canopy.tsv)
    $matched.focus | each {|v|$v | update fixed ($v.fixed | to nuon) | update oracle ($v.oracle | to nuon)} |
        to tsv | save --raw ($out | path join joint.tsv)
    $packet | save --raw ($out | path join packet.json)
    {sha256:$digest qualification_evidence:false groups:$matched.groups
        prices:($bill.edge.rows + $audit.direct.rows + $audit.canopy.rows)
        records:$views.physical.reads pairs:$views.repair.counts.pairs rejected:$checks.negative.rejected} | to json -r
}
