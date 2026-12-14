#!/usr/bin/env nu
use std assert
use splice-audit.nu [hot fields]
use splice-lifetime.nu lifetime
use splice-history.nu history

def sha [path:path] {open --raw $path | hash sha256}

def frozen [dir:path] {
    let inputs = [
        [name sha];
        [field-inputs.sha256 '9797fe787975d82863424795a6955108ceae2f0b090a656a280752df866a0d83']
        [cost-inputs.sha256 'f58658230ccd5c938a62f51d936e946738580e07978371abef4c5a0f1a902629']
        [frozen.sha256 'fd3ee2589c541fbdbdd4630dfe373e4e3e9e3e4c1a41a406ad176e08ef11c0ca']
        [sources.sha256 'ceddb033bd5a1dc5431ce0c719f4c02504f7e9c1ce7fbdcde2e7169c65d1563d']
    ]
    for manifest in $inputs {
        let path = $dir | path join $manifest.name
        assert ((sha $path) == $manifest.sha) $"changed input manifest ($path)"
        let entries = open --raw $path | lines | parse '{digest}  {name}'
        for r in $entries {assert ((sha ($dir | path join $r.name)) == $r.digest) $"changed ($r.name)"}
    }
    let profile = open docs/research/splice-plan.json
    let previous = open --raw ($dir | path join first-22.out) | from json
    let admission = open ($dir | path join admission.nuon)
    assert (($previous | length) == 22 and $previous.21.note == (open docs/research/ingress-021.json))
    assert ($admission.observations == $previous.21.run_id and $profile.ingress_sha256 == $previous.21.note.evidence_sha256)
    for item in [[prior file]; [ingress ingress.json] [mix mix.json] [ledger ledger.ndjson] [boundaries boundaries.out]] {
        assert (($profile | get $"($item.prior)_sha256") == (sha ($dir | path join $item.file)))
    }
    let plans = [[name file]; [plan profile.frozen.json] [protocol protocol.frozen.md] [cost cost.frozen.md] [fields fields.frozen.md]] |
        each {|d|
            let h = sha ($dir | path join $d.file)
            let ext = $d.file | path parse | get extension
            assert ($h == (sha $"docs/research/splice-($d.name).($ext)"))
            {name:$d.name sha:$h}
        } | transpose -ird
    {profile:$profile plans:$plans previous:$previous.21.run_id manifests:$inputs}
}

def stage [dir:path name:string cmd:list<string>] {
    let actual = (^timeout -k 10s 4100s ...$cmd | complete)
    assert ($actual.exit_code == 0) $"($name) failed: ($actual.stderr)"
    let hash = $actual.stdout | hash sha256
    assert ($hash == (sha ($dir | path join $"($name).out"))) $"changed ($name)"
    $actual.stdout | from json
}

def audit [d:path b:path p:record] {
    let probe = $b | path join splice-probe
    let io = $b | path join splice-recovery
    let model = stage $d model [$probe model]
    let clock = stage $d verified [$probe verify ($d | path join chronology.json)]
    let measured = open --raw ($d | path join measured.out) | from json
    assert ($clock.ok and $clock.probe_sha256 == $measured.sha256 and $measured.rows == $clock.rows)
    let schedules = stage $d schedule [($b | path join prefix-audit) splice $d]
    let field = stage $d fields [($b | path join splice-fields) $d]
    let cold = stage $d cost [($b | path join splice-cost) $d]
    let verified = stage $d io-verified [$io verify ($d | path join recovery)]
    assert ($verified.ok and $verified.cells == 24)
    assert ($model.plan_sha256 == $p.plan and $model.protocol_sha256 == $p.protocol)
    assert ($schedules.plan_sha256 == $p.plan and $schedules.probe_sha256 == $clock.probe_sha256)
    assert ($field.extension_sha256 == $p.fields and $field.plan_sha256 == $p.plan)
    assert ($cold.cost_sha256 == $p.cost and $cold.protocol_sha256 == $p.protocol)
    assert ($verified.plan_sha256 == $p.plan and $verified.protocol_sha256 == $p.protocol)
    let mutations = open --raw ($d | path join mutations.out) | from json
    assert ($mutations.rejected == 45 and $model.controls == $clock.controls and ($clock.controls | length) == 18)
    {clock:$clock mutations:$mutations schedule_checks:$schedules.boundaries causal_checks:$schedules.causal}
}

def main [data:path out:path --bins:path = 'target/release' --recorded] {
    assert (not ($out | path exists)) 'fresh output required'
    let d = $data | path expand
    let input = frozen $d
    let checks = audit $d ($bins | path expand) $input.plans
    let names = [chronology.json machine.nuon measured.out model.out schedule.out verified.out fields.out cost.out recovery.out io-verified.out mutations.out]
    let roots = $names | each {|s|{name:$s hash:(sha ($d | path join $s))}} | transpose -ird
    let timing = hot $d
    let field = fields $d
    let placement = lifetime $d
    let disk = history $d
    let raw = ({
        schema:'qoredb-splice/evidence/v1' qualification_evidence:false
        plan_sha256:$input.plans.protocol roots:$roots prior:$input
        checks:$checks timing:$timing fields:$field lifetime:$placement recovery:$disk
    } | to json -r)
    let digest = $raw | hash sha256
    if $recorded {
        let note = open docs/research/splice-022.json
        assert ($note.evidence_sha256 == $digest and $note.change.plan_sha256 == $input.plans.protocol)
        assert ($note.task == $input.profile.task)
    }
    mkdir $out
    $raw | save --raw ($out | path join packet.json)
    $placement.slices | each {|v|
        $v | reject storage joint | merge {storage:($v.storage | to nuon) joint:($v.joint | to nuon)}
    } | to tsv | save --raw ($out | path join deployment.tsv)
    $disk.work | each {|r|{layout:$r.layout} | merge $r.trial} | to tsv | save --raw ($out | path join recovery.tsv)
    {sha256:$digest qualification_evidence:false timed:$checks.clock.timed cells:$disk.counts.cells
        mutations:$checks.mutations.rejected schedules:$checks.schedule_checks prices:$placement.checked} | to json -r
}
