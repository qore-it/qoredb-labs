#!/usr/bin/env nu
use std assert
use prefix-model.nu [clocks ablation critical timings]
use prefix-history.nu verify-history

def digest [file:path] {open --raw $file | hash sha256}
def stage [data:path name:string] {open --raw ($data | path join $"($name).out") | from json}

def replay [data:path name:string cmd:list<string>] {
    let r = (^timeout -k 10s 1800s ...$cmd | complete)
    assert ($r.exit_code == 0) $"($name) failed: ($r.stderr)"
    assert ($r.stdout == (open --raw ($data | path join $"($name).out"))) $"changed ($name) proof"
    $r.stdout | from json
}

def combine [report:record prior:record] {
    assert (($report.rows | length) == 480 and $report.modes == (open docs/research/prefix-plan.json).modes)
    $report.rows | enumerate | each {|e|
        let r = $e.item
        let v = $r.counts
        let base = $prior.results | get $e.index
        assert ($r.deployment == ($base | select pb layout demand slow shape))
        assert ($base.fit == $v.storage and $v.calendars == 192 and $base.joint == $v.joint.1)
        assert ($v.joint.4 >= $v.joint.2 and $v.joint.2 >= $v.joint.1 and $v.joint.9 >= $v.joint.4)
        assert ($v.joint.7 <= $v.joint.6 and $v.joint.6 <= $v.joint.5 and $v.joint.7 <= $v.joint.8)
        assert ($v.causal.0 <= $v.joint.4 and $v.causal.1 <= $v.joint.4 and $v.causal.2 <= $v.joint.7 and $v.causal.3 <= $v.joint.7)
        $r.deployment | merge {storage:$v.storage} | merge ($report.modes | zip $v.joint | into record) |
            merge ($report.causal | zip $v.causal | into record) |
            merge {separate:$v.directional.4 credit:$v.overlap.4 uncached:$v.uncached.4 worst:$v.worst.4}
    }
}

def main [data:path out:path --bins:path = "target/release" --recorded] {
    assert (not ($out | path exists)) "fresh output required"
    let spec = open docs/research/prefix-plan.json
    let ph = digest docs/research/prefix-plan.json
    let plan = open --raw docs/research/prefix-protocol.md
    let extension = open --raw docs/research/prefix-stripes.md
    let tie = open --raw docs/research/prefix-tie.md
    let mix = $data | path join mix.json
    let topo = $data | path join topology.json
    let ledger = $data | path join ledger.ndjson
    let timing = $data | path join timing.out
    let proofs = $data | path join proofs
    let stripes = $data | path join stripes.out
    let supplemental = $data | path join stripe-audit.out
    let late = $data | path join tie.out
    let cpu = $data | path join gate.out
    let checker = $bins | path join prefix-audit
    assert ((digest $mix) == $spec.mix_sha256 and $spec.mix_sha256 == (open docs/research/mix-017.json).evidence_sha256)
    assert ((digest $topo) == $spec.topology_sha256 and $spec.topology_sha256 == (open docs/research/topology-019.json).evidence_sha256)
    assert ((digest $ledger) == $spec.ledger_sha256 and ($plan | str contains $ph))
    assert (($extension | str contains (digest $timing)) and ($extension | str contains (digest ($data | path join joint.out))))
    assert (($tie | str contains (digest $stripes)) and ($tie | str contains (digest $supplemental)))
    let study = stage $data timing
    let inverse = replay $data reverse [$checker $mix $timing $proofs]
    let joint = replay $data joint [($bins | path join prefix-joint) $mix $timing $topo $ledger]
    let sweep = replay $data stripe-audit [$checker stripes $mix $timing $proofs $ledger $stripes ($data | path join stripe-proofs)]
    let tied = replay $data tie-audit [$checker tie $mix $proofs $supplemental $late ($data | path join tie-proofs)]
    let meters = replay $data gate-verify [($bins | path join prefix-gate) verify $cpu]
    let history = stage $data durable
    let binding = $plan | hash sha256
    assert ($meters.gate_sha256 == (digest $cpu) and $meters.extension_sha256 == ($extension | hash sha256))
    assert ($history.plan_sha256 == $ph and $history.protocol_sha256 == $binding)
    let cost = verify-history $data $history
    let primary = clocks primary $study.primary $inverse.primary $spec
    let fresh = clocks fresh $study.fresh $inverse.fresh $spec
    let grid = combine $joint (open $topo)
    let extra = ablation $sweep $tied
    let hard = critical $data
    let counters = timings (stage $data gate) $hard.bulk_limit_ns
    let roots = ([timing reverse joint stripes stripe-audit tie tie-audit durable gate gate-verify] | each {|name|
        {name:$name digest:(digest ($data | path join $"($name).out"))}
    } | transpose -ird)
    let cut = $primary.totals | where mode == Cut | get 0
    assert ($cut.probe == 87 and $cut.impossible == 20 and ($fresh.totals | where mode == Cut | get 0.probe) == 114)
    let packet = ({
        schema:"qoredb-prefix/evidence/v1" qualification_evidence:false
        plan_sha256:$binding extension_sha256:($extension | hash sha256) tie_sha256:($tie | hash sha256)
        profile:$spec roots:$roots critical:$hard
        modes:($primary.totals | append $fresh.totals) joint:$grid
        experiment:$extra.summary stripe_storage:$extra.priced bulk_only_ns:$tied.bulk_only_ns
        gate:$counters checked:$meters recovery:$history.counts physical:$cost controls:$history.controls_summary
    } | to json -r)
    let sha = $packet | hash sha256
    if $recorded {
        let note = open docs/research/prefix-020.json
        assert ($note.change.plan_sha256 == $binding and $note.evidence_sha256 == $sha) "recorded packet mismatch"
    }
    mkdir $out
    $packet | save --raw ($out | path join packet.json)
    $primary.profile | to tsv | save --raw ($out | path join primary.tsv)
    $fresh.profile | to tsv | save --raw ($out | path join transfer.tsv)
    $grid | to tsv | save --raw ($out | path join deployment.tsv)
    $extra.entries | to tsv | save --raw ($out | path join stripes.tsv)
    $extra.priced | to tsv | save --raw ($out | path join stripe-storage.tsv)
    $cost | to tsv | save --raw ($out | path join history.tsv)
    $counters | to tsv | save --raw ($out | path join cpu.tsv)
    {sha256:$sha calendars:(($primary.profile | length) + ($fresh.profile | length)) history:$history.cells timed:$meters.timed} | to json -r
}
