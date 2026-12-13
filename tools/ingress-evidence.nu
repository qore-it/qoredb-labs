#!/usr/bin/env nu
use std assert
use ingress-model.nu model
use ingress-measure.nu measure

def digest [path:path] {open --raw $path | hash sha256}

def frozen [data:path] {
    let plan = open docs/research/ingress-plan.json
    let profile = digest docs/research/ingress-plan.json
    let proposal = digest docs/research/ingress-protocol.md
    let extension = digest docs/research/ingress-advance.md
    let prefix = open ($data | path join prefix.json)
    let history = open ($data | path join first-21.json)
    let basis = open ($data | path join basis.nuon)
    assert (($history | length) == 21 and $history.20.run_id == $basis.observation)
    assert ($history.20.note == (open docs/research/prefix-020.json))
    assert ($history.20.note.evidence_sha256 == $plan.prefix_sha256)
    assert ($basis.profile == $profile and $basis.plan == $proposal)
    assert ($proposal == (digest ($data | path join protocol.frozen.md)))
    assert ($profile == (digest ($data | path join profile.frozen.json)))
    assert ($extension == (digest ($data | path join advance.frozen.md)))
    for key in [gate timing stripe-audit tie-audit] {
        assert (($prefix.roots | get $key) == (digest ($data | path join $"($key).out")))
    }
    let freeze = digest ($data | path join extension.sha256)
    assert ($freeze == '52b038ac6e7812b43a98999d4997519cfda3edd872674b96c22b43d630062c5d')
    for list in [extension.sha256 frozen.sha256] {
        let entries = open --raw ($data | path join $list) | lines | parse '{sha}  {file}'
        for entry in $entries {
            assert ($entry.sha == (digest ($data | path join $entry.file))) $"frozen ($entry.file) changed"
        }
    }
    {profile:$plan plan_sha256:$proposal profile_sha256:$profile extension_sha256:$extension
        freeze_sha256:$freeze previous:$basis.observation cpu_sha256:(digest ($data | path join cpu.nuon))}
}

def main [data:path out:path --bins:path = 'target/release' --recorded] {
    assert (not ($out | path exists)) 'fresh output required'
    let dir = $data | path expand
    let bin = $bins | path expand
    let index = frozen $dir
    let grid = model $dir $bin
    let observed = measure $dir $bin
    let stages = [graph boundaries reverse prices probe verified-probe advance recovery verified-recovery]
    let roots = $stages | each {|name|
        {name:$name hash:(digest ($dir | path join $"($name).out"))}
    } | transpose -ird
    let packet = {schema:'qoredb-ingress/evidence/v1' qualification_evidence:false} |
        merge $index | merge {roots:$roots model:$grid} | merge $observed | to json -r
    let hash = $packet | hash sha256
    if $recorded {
        let note = open docs/research/ingress-021.json
        assert ($note.change.plan_sha256 == $index.plan_sha256 and $note.task == $index.profile.task)
        assert ($hash == $note.evidence_sha256) "recorded packet mismatch"
    }
    let cpu = $observed.cpu | each {|g|
        $g.timings | each {|t|$g | reject timings | merge $t}
    } | flatten
    let tables = $observed.early | select prices deployments by_bulk failures |
        merge {cpu:$cpu recovery:$observed.recovery.work} | transpose name rows |
        each {|v|{name:$v.name text:($v.rows | to tsv)}}
    mkdir $out
    for table in $tables {
        $table.text | save --raw ($out | path join $"($table.name).tsv")
    }
    $packet | save --raw ($out | path join packet.json)
    {sha256:$hash timed:($observed.cpu.n | math sum) cells:$observed.recovery.counts.cells
        solves:$observed.early.solves qualification_evidence:false} | to json -r
}
