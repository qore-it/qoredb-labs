#!/usr/bin/env nu
use std assert
use domain-oracle.nu inventory
use domain-bills.nu bill

const ARMS = [Native Renewable Learned]
const TRIALS = [integrated second third]
def sha [p:path] {open --raw $p | hash sha256}
def stage [d:path n:string] {open --raw ($d | path join $"($n).out") | from json}

def binding [d:path] {
    let root = sha ($d | path join repeat.sha256)
    assert ($root == '66c8c9ac12a5250c1b6136aba9b0c686569d08c50a6b8d55d7f11b85a4bfdd1b')
    for list in [repeat.sha256 frozen.sha256] {
        let entries = open --raw ($d | path join $list) | lines | parse '{digest}  {file}'
        for row in $entries {assert ((sha ($d | path join $row.file)) == $row.digest) $"changed input ($row.file)"}
    }
    let docs = [plan.json protocol.md repeat.md] | each {|f|
        let hash = sha ($d | path join $f)
        assert ($hash == (sha $"docs/research/domain-($f)"))
        {name:$f hash:$hash}
    } | transpose -ird
    let spec = open ($d | path join plan.json)
    let admitted = open ($d | path join admission.nuon)
    let prior = stage $d first-26
    assert ($spec.arms == $ARMS and not $spec.qualification_evidence and $spec.payload_floor == 2000000000000000)
    assert (($prior | length) == 26 and $prior.25.note == (open docs/research/weave-025.json))
    assert ($spec.previous == $admitted.packet and $admitted.files == 225 and $admitted.observation == $prior.25.run_id)
    assert ($admitted.packet == (sha ($d | path join weave.json)))
    let tests = stage $d controls
    assert ($tests.rejected == 39 and ($tests.tests | uniq | length) == 17 and $tests.anchor == (stage $d measured).sha256)
    {root:$root plans:$docs previous:$admitted.observation spec:$spec tests:$tests}
}

def assess [bin:path dir:path restored:record arm:record] {
    let p = $dir | path join $"($arm.arm)-screen.json"
    let audit = open $p
    let measured = $restored.restored | where name == $arm.arm | get 0
    assert ($measured.screen_sha256 == (sha $p))
    assert ($audit.screen == 'reduced-synthetic' and $audit.source == $restored.sha256 and $audit.claim == none)
    assert ($audit.history == $restored.history and $audit.goals.goal == [G01 G02 G03 G04 G05 G06 G07 G08 G09])
    assert ($audit.goals | all {|g|not $g.qualified and ($g.open | str length) > 0})
    if $arm.arm != Native {
        assert ($measured.index_loss.branch == [0 1 2])
        for e in $measured.index_loss {
            assert ($e.cuts == [8 80] and $e.to > $e.from and $e.missing_refused and $e.forged_refused and $e.old_refused)
        }
    }
    let invocation = ^timeout -k 5s 60s ($bin | path join qoredb-goals) assess --screen $p --json | complete
    assert ($invocation.exit_code == 3) $invocation.stderr
    let gate = $invocation.stdout | from json
    assert ($gate.outcome == refuted and $gate.reason == synthetic_screen and $gate.below_capacity_floor)
    assert ($gate.gate == 'qoredb.multi-pb.v1' and $gate.report_sha256 == $measured.screen_sha256)
    assert ($gate.screen_reported_ok == $arm.mixed.screen and $gate.logical_payload_bytes == 91077)
    {name:$arm.arm gate:$gate restored:$measured}
}

def arm-check [dir:path trial:string bin:path envdir:path restored:record report:record arm:record] {
    let a = $dir | path join $arm.arm
    let log = open ($a | path join history.json)
    let data = open ($a | path join arm.json)
    let exams = open ($a | path join exams.json)
    let mixed = open ($a | path join mixed.json)
    let sealed = open ($a | path join seal.json)
    let case = $data.observations ++ $exams
    let oracle = inventory $log $case
    assert ($oracle.inventory == $report.inventory and $data.inventory == $oracle.inventory)
    assert ($oracle.root_positions == $data.subscriber.positions)
    assert ($data.head == $report.head and $data.head == $sealed.head and $data.seal == $sealed.sha256)
    assert ($sealed.config.generation == 2 and $sealed.config.domain == $report.domain)
    assert ($sealed.members.member == [0 1 2] and $sealed.members.name == [learner '1' '2'])
    assert (($sealed.members.stores | flatten | get bytes | math sum) == $sealed.bytes)
    assert ($data.losses.phase == [Accepted Applied] and $data.losses.signal == [9 9])
    assert ($data.losses.recovered.slot == [9 10] and $data.losses.receipt.sequence == [9 10])
    assert ($data.promoted_retries == 8 and $data.restored.certified == 8 and $data.restored.direct == 10)
    assert ($data.voters | all {|v|$v.snapshot.head == $report.head and $v.publication.durable == 80 and $v.publication.debt == 0})
    assert ($data.subscriber.initial == 4 and $data.subscriber.following == 44)
    assert ($data.restored.regenerated.deliveries == [49 12 10] and $data.restored.regenerated.queries == 108)
    let receipt = assess $bin $envdir $restored $arm
    let costs = bill $trial $report $data $mixed $oracle
    let signatures = $log | each {|r|
        let op = $r.intent.request
        {id:$op.id actor:$r.intent.actor body:$op.action verdict:$r.verdict sequence:$r.receipt.sequence
            events:$r.receipt.events base:$op.base.cut.through branch:$op.base.branch policy:$op.base.policy}
    }
    let reads = $data.published_reads | select branch position through answers
    let lineage = {operations:$signatures observation:$oracle.signatures reads:$reads feed:$data.subscriber.positions} |
        to json -r | hash sha256
    {trial:$trial arm:$arm.arm lineage:$lineage service:$costs gate:$receipt oracle:$oracle}
}

def inspect [name:string d:path dir:path bin:path input:record fresh:bool] {
    let root = $d | path join $name
    let claimed = stage $d (if $name == integrated {'measured'} else {$name})
    let vname = if $name == integrated {'checked'} else {$"checked-($name)"}
    let restored = stage $d $vname
    let report = open ($root | path join evidence.json)
    assert ((sha ($root | path join evidence.json)) == $claimed.sha256 and $restored.sha256 == $claimed.sha256)
    assert ($report.plan_sha256 == $input.plans."protocol.md" and $report.profile_sha256 == $input.plans."plan.json")
    assert ($report.history == $claimed.history and $restored.history == $claimed.history and $restored.ok)
    assert (not $report.qualification_evidence and not $report.representative and $report.measured)
    assert ($report.arms == $claimed.arms and $report.arms.arm == $ARMS and ($report.checks | uniq | length) == 49)
    for item in ($report.files | transpose path hash) {
        assert ($item.hash == (sha ($root | path join $item.path)))
    }
    for f in [train.jsonl heldout.jsonl] {assert ((sha ($root | path join $f)) == (sha ($d | path join $f)))}
    let calibration = open ($root | path join calibration.json)
    assert ($calibration.invalid_refused and $calibration.report.screening_only and $calibration.report.heldout_samples == 105)
    let verified = if $fresh {
        let scratch = $dir | path join $vname
        let r = ^timeout -k 10s 6900s ($bin | path join qoredb-reference) verify $root $claimed.sha256 $scratch | complete
        assert ($r.exit_code == 0 and ($r.stdout | from json) == $restored) $r.stderr
        $scratch
    } else {$d | path join $vname}
    let rows = $report.arms | each {|a|arm-check $root $name $bin $verified $restored $report $a}
    assert (($rows.lineage | uniq | length) == 1)
    assert ($rows.1.service.eligible == $rows.2.service.eligible)
    {trial:$name source:$claimed.sha256 history:$report.history domain:$report.domain head:$report.head
        model:$calibration.artifact_sha256 training_ns:$calibration.duration_ns rows:$rows}
}

def main [data:path out:path --bins:path = 'target/release' --recorded --restore] {
    let d = $data | path expand
    let b = $bins | path expand
    let input = binding $d
    assert (not ($out | path exists)) 'fresh destination required'
    mkdir $out
    let all = $TRIALS | each {|n|inspect $n $d $out $b $input $restore}
    let rows = $all.rows | flatten
    assert (($rows | length) == 9 and ($rows.lineage | uniq | length) == 1 and ($all.history | uniq | length) == 3)
    let observations = $all | each {|r|$r | reject rows}
    let packet = {schema:'qoredb-domain/joint/v1' qualification_evidence:false plan_sha256:$input.plans."protocol.md"
        input:$input trials:$observations arms:$rows.service gates:$rows.gate inventory:$rows.0.oracle
        logical_sha256:$rows.0.lineage} | to json -r
    let digest = $packet | hash sha256
    if $recorded {
        let note = open docs/research/domain-026.json
        assert ($note.evidence_sha256 == $digest and $note.task == $input.spec.task)
        assert ($note.change.plan_sha256 == $input.plans."protocol.md")
    }
    $packet | save --raw ($out | path join packet.json)
    $rows.service | to tsv | save --raw ($out | path join costs.tsv)
    {sha256:$digest logical_sha256:$rows.0.lineage histories:($all | length) arms:($rows | length)
        reconciled:($rows.oracle.claims | math sum) qualification_evidence:false} | to json -r
}
