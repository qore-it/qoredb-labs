#!/usr/bin/env nu
use std assert
use weave-bind.nu [bind sha stage require]
use weave-cost.nu costs
use weave-policy.nu decisions
use weave-depth.nu depths
use weave-lines.nu certificates
use weave-physical.nu physical

def rerun [d:path b:path] {
    let jobs = [
        [name cmd];
        [depth [($b | path join weave-depth) $d]]
        [verify [($b | path join weave-files) verify $d ($d | path join physical)]]
        [price [($b | path join splice-cost) weave $d]]
        [joint [nu tools/weave-joint.nu $d]]
        [lines [($b | path join weave-lines) $d]]
    ]
    let reviewed = $jobs | par-each --threads 4 --keep-order {|j|
        let r = ^timeout -k 15s 3900s ...$j.cmd | complete
        assert ($r.exit_code == 0) $"($j.name) failed: ($r.stderr)"
        assert (($r.stdout | hash sha256) == (sha $d $"($j.name).out")) $"($j.name) was not reproduced"
        $j.name
    }
    assert ($reviewed == $jobs.name)
    let verify = stage $d verify
    assert ($verify.ok and $verify.sha256 == (sha $d physical.out))
    $reviewed
}

def main [data:path out:path --bins:path = 'target/release' --recorded] {
    let d = $data | path expand
    let b = $bins | path expand
    assert (not ($out | path exists)) 'fresh evidence destination required'
    let input = bind $d
    for label in [physical depth price] { require (stage $d $label) $input.sha $label }
    let checked = rerun $d $b
    let cli = stage $d cli
    let controls = stage $d controls
    assert ($cli.ok and $cli.rejected == 9 and $cli.successor.0.before == $cli.successor.1.before)
    assert ($cli.successor.0.after != $cli.successor.1.after)
    assert ($controls.no_clobber and ($controls.inputs | uniq | length) == 9)
    assert (($controls.prices | uniq | length) == 11 and ($controls.joint | uniq | length) == 4)
    assert (($controls.lines | uniq | length) == 5 and $controls.rejected == 36 and ($controls.files | uniq | length) == 6)
    let coverage = depths ($d | path join depth.out)
    assert $coverage.ok ($coverage.failures | to nuon)
    let views = physical $d
    let billing = costs $d
    let score = decisions $d
    let proofs = certificates $d
    assert ($coverage.ok and $billing.ok and $score.ok and $proofs.ok and $views.ok)
    let names = [cli depth physical verify price joint lines controls]
    let roots = $names | each {|n|{name:$n hash:(sha $d $"($n).out")}} | transpose -ird
    let packet = {schema:'qoredb-weave/evidence/v1' qualification_evidence:false plan_sha256:$input.sha.protocol
        input:$input roots:$roots reproduced:$checked cli:$cli controls:$controls
        depth:$coverage bills:($billing | reject focus) choices:($score | reject matched)
        lines:($proofs | reject cases) physical:$views} | to json -r
    let digest = $packet | hash sha256
    if $recorded {
        let decision = open docs/research/weave-025.json
        assert ($decision.evidence_sha256 == $digest and $decision.task == $input.plan.task)
        assert ($decision.change.plan_sha256 == $input.sha.protocol)
    }
    mkdir $out
    $packet | save --raw ($out | path join packet.json)
    $billing.focus | to tsv | save --raw ($out | path join binding.tsv)
    $score.scenarios | to tsv | save --raw ($out | path join rules.tsv)
    $proofs.cases | to tsv | save --raw ($out | path join lines.tsv)
    $score.matched | to json -r | save --raw ($out | path join clocks.json)
    {sha256:$digest rows:$billing.rows limits:$billing.limits comparisons:$score.groups
        qualification_evidence:false} | to json -r
}
