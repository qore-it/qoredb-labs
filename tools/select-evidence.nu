#!/usr/bin/env nu
use std assert
use select-switch.nu switches
use select-prices.nu prices
use select-compact.nu compact-study
use select-policies.nu policies
use select-physical.nu records

def sha [path:path] {open --raw $path | hash sha256}
def stage [d:path name:string] {open --raw ($d | path join $"($name).out") | from json}

def bind [d:path] {
    let root = sha ($d | path join extension.sha256)
    assert ($root == '16f09e9e07274d948e602c41cd82fd7cae2cfae860509fb578eec639d844a428')
    for file in [extension.sha256 frozen.sha256] {
        let entries = open --raw ($d | path join $file) | lines | parse '{hash}  {file}'
        for row in $entries {
            assert ((sha ($d | path join $row.file)) == $row.hash) $"changed frozen ($row.file)"
        }
    }
    let plans = [[name path];[plan profile.frozen.json] [protocol protocol.frozen.md] [cost cost.frozen.md] [compact compact.frozen.md]] |
        each {|f|
            let hash = sha ($d | path join $f.path)
            let ext = ($f.path | path parse).extension
            assert ((sha $"docs/research/select-($f.name).($ext)") == $hash)
            {name:$f.name hash:$hash}
        } | transpose -ird
    let profile = open docs/research/select-plan.json
    let previous = stage $d first-24
    let admission = open ($d | path join admission.nuon)
    assert (($previous | length) == 24 and $previous.23.note == (open docs/research/edge-023.json))
    assert ($previous.23.note.evidence_sha256 == $profile.edge_sha256)
    assert ($admission.observations == $previous.23.run_id and $admission.receipts.verified and $admission.receipts.files == 1838)
    let sources = [routing.nuon completeness.nuon] | each {|file|open ($d | path join $file) | get sources | length}
    assert ($sources == [18 15])
    {root:$root profile:$profile plans:$plans prior:$previous.23.run_id sources:$sources}
}

def rerun [d:path b:path] {
    let t = $b | path join select-study
    let p = $b | path join splice-cost
    let jobs = [
        [name cmd];
        [switches [($b | path join select-switch)]]
        [verify [$t verify $d ($d | path join history)]]
        [recovery [$t audit-install $d ($d | path join install)]]
        [verified-repair [($b | path join select-repair) verify $d ($d | path join coded)]]
        [price [$p select $d]]
        [audit-compact [$t audit-compact $d ($d | path join compact)]]
        [compact-price [$p compact $d]]
        [joint [nu tools/select-joint.nu $d]]
    ]
    let checked = $jobs | par-each --threads 4 --keep-order {|job|
        let r = ^timeout -k 10s 4400s ...$job.cmd | complete
        assert ($r.exit_code == 0) $"($job.name): ($r.stderr)"
        assert (($r.stdout | hash sha256) == (sha ($d | path join $"($job.name).out"))) $"changed ($job.name)"
        $job.name
    }
    assert ($checked == $jobs.name)
    assert ((stage $d installed) == (stage $d recovery))
    for name in [verify verified-repair audit-compact] {assert (stage $d $name).ok}
    let controls = stage $d mutations
    let test = stage $d switch-tests
    let price_tests = stage $d price-tests
    assert ($price_tests.ok and $price_tests.mutations == 3)
    assert ($test.ok and $test.intervals == 227 and $test.witnesses == 80 and $test.controls == 41)
    assert ($controls.no_clobber == 5 and $controls.rejected == 63)
    assert (($controls.files | uniq | length) == 32 and ($controls.guards.rejected | uniq | length) == 22)
    assert ($controls.guards == (stage $d guards))
    {checked:$checked controls:$controls switch_tests:$test price_tests:$price_tests}
}

def main [data:path out:path --bins:path = 'target/release' --recorded] {
    let d = $data | path expand
    let b = $bins | path expand
    assert (not ($out | path exists)) 'fresh destination required'
    let input = bind $d
    let checks = rerun $d $b
    let reports = [switch physical prices compact policies] | par-each --threads 4 --keep-order {|name|
        let result = match $name {
            switch => {switches $d}
            physical => {records $d}
            prices => {prices $d}
            compact => {compact-study $d}
            policies => {policies $d}
        }
        assert $result.ok $"failed independent ($name)"
        {name:$name report:$result}
    } | transpose -ird
    assert (($reports | columns) == [switch physical prices compact policies])
    let stages = [switches switch-tests physical verify installed recovery repair verified-repair price
        compact audit-compact compact-price guards mutations joint price-tests]
    let roots = $stages | each {|n|{name:$n sha:(sha ($d | path join $"($n).out"))}} | transpose -ird
    let packet = {schema:'qoredb-select/evidence/v1' qualification_evidence:false plan_sha256:$input.plans.protocol
        input:$input roots:$roots audit:$checks reports:$reports} | to json -r
    let digest = $packet | hash sha256
    if $recorded {
        let note = open docs/research/select-024.json
        assert ($note.evidence_sha256 == $digest and $note.task == $input.profile.task)
        assert ($note.change.plan_sha256 == $input.plans.protocol)
    }
    mkdir $out
    $packet | save --raw ($out | path join packet.json)
    $reports.compact.focus | to tsv | save --raw ($out | path join compact.tsv)
    $reports.policies.stats | to tsv | save --raw ($out | path join policies.tsv)
    {sha256:$digest stages:($stages | length) deployments:(1216 + $reports.compact.deployments)
        groups:$reports.policies.groups qualification_evidence:false} | to json -r
}
