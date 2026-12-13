#!/usr/bin/env nu
use std assert
use mix-cost.nu [charge anchor]
use mix-receipts.nu check-gate

const protocol = "docs/research/mix-protocol.md"
const extension = "docs/research/mix-extension.md"
const profile = "docs/research/mix-plan.json"

def read-stage [data name] {open --raw ($data | path join $"($name).out")}

def replay [root auditor fresh] {
    let file = if $fresh {"fresh"} else {"timing"}
    let directory = if $fresh {"fresh-proofs"} else {"proofs"}
    let stored = if $fresh {"comparison-fresh"} else {"comparison"}
    let input = ($root | path join $"($file).out")
    let proof = ($root | path join $directory)
    let r = (^timeout -k 5s 420s $auditor $input $proof | complete)
    assert ($r.exit_code == 0) $r.stderr
    assert ($r.stdout == (read-stage $root $stored)) $"altered ($stored) verification"
    let audit = ($r.stdout | from json)
    let raw = (open --raw $input)
    assert (($raw | hash sha256) == $audit.timing_sha256)
    let row = ($raw | from json)
    assert (($row.rows | length) == $audit.cases)
    assert (not $audit.qualification_evidence and not $row.qualification_evidence)
    assert ($audit.timers == 6 * $audit.cases)
    let steps = if $fresh {[16000 32000 64000]} else {[32000]}
    assert (($audit.contrasts | length) == $audit.cases * ($steps | length))
    assert ($audit.counterexample.limited == null and $audit.counterexample.plain.end_ns == 1041600)
    for w in $audit.contrasts {
        let s = ($row.rows | get $w.id)
        assert ($w.step_ns in $steps)
        assert ($w.possible == (($s.merge.step_ns? | default (-1)) >= $w.step_ns))
        if $w.step_ns == 32000 {
            assert (($w.plain != null) == (($s.timer_mask bit-and 4) != 0))
        }
        if $w.plain != null or $w.limited != null {assert $w.possible}
    }
    {timing:$row audit:$audit}
}

def core [r] {
    let steps = ($r.merge.step_ns? | default (-1))
    let ticket = ($r.ticket.step_ns? | default (-1))
    assert ($steps <= $r.work.mean_ceiling_ns and $steps >= $ticket)
    assert (($steps >= 32000) == (($r.min_hold_bytes | default 1000001) <= 1000000))
    if $r.timer_mask > 0 {assert ($steps >= 32000)}
    if $r.merge != null {
        assert ($r.merge.max_reply_ns.0 <= 1000000 and $r.merge.max_reply_ns.1 <= 8000000)
        assert ($r.merge.waves * 8 >= $r.case.small + $r.case.bulk)
        if $r.case.hot {assert ($r.merge.waves >= $r.case.small // 4)}
    }
    $r.case | merge {
        id:$r.id mean:$r.work.mean_ceiling_ns max:$steps ticket:$ticket
        min_hold:$r.min_hold_bytes peak:$r.merge.peak_bytes? max_wave_bytes:$r.merge.max_guarded_bytes?
        small_wait:$r.work.max_prepare_ns.0 bulk_wait:$r.work.max_prepare_ns.1
        known_payload:$r.work.stage deferred_payload:($r.work.offered_bytes - $r.work.metadata - $r.work.stage)
        timer_mask:$r.timer_mask
    }
}

def switches [audit] {
    $audit.contrasts | group-by step_ns | transpose step group | each {|s|
        let c = $s.group
        {
            step_ns:($s.step | into int)
            cases:($c | length) possible:($c | where possible | length)
            plain:($c | where plain != null | length)
            limited:($c | where limited != null | length)
            gains:($c | where plain == null and limited != null | each {|x| $x.id})
            losses:($c | where plain != null and limited == null | each {|x| $x.id})
        }
    }
}

def combined [audit prices] {
    [2 10] | each {|pb|
        let budgets = ($prices | where pb == $pb)
        $audit.contrasts | group-by step_ns | transpose step cases | each {|s|
            let fits = ($s.cases | where {|v| ($budgets | get $v.id | get elastic)})
            {
                pb:$pb step_ns:($s.step | into int) possible:($fits | where possible | length)
                plain:($fits | where plain != null | length) limited:($fits | where limited != null | length)
                gains:($fits | where plain == null and limited != null | length)
                losses:($fits | where plain != null and limited == null | length)
            }
        }
    } | flatten
}

def critical [root] {
    # Every hot quartet in the initial burst needs a separate read.
    let state = (rows ($root | path join proofs 190.json))
    let first = ($state.0.lanes.0 | where at_ns == 0)
    let hot = ($first | where hot | length)
    let due = ($first | get by_ns | math min)
    let serial = ($first | get serial_ns | math sum) + $state.0.lanes.1.0.serial_ns
    assert ($first.4.after_other == 1 and $hot == 45 and ($first | length) == 180)
    let upper = (($due * 80 // 100) - $serial) // $hot
    assert ($state.1.merge.step_ns == $upper)
    let witnesses = ([189 191] | each {|id|
        let x = (rows ($root | path join proofs $"($id).json"))
        let bulk = $x.0.lanes.1.0
        let waiting = ($x.0.lanes.0 | where at_ns == 0 | skip 4)
        assert ($waiting.0.after_other == 1)
        let bound = $bulk.ready_ns + ((($bulk.serial_ns + ($waiting | get serial_ns | math sum)) * 5 + 3) // 4)
        assert ($bound > $due and $x.1.merge == null)
        {id:$id ready_ns:$bulk.ready_ns earliest_ns:$bound}
    })
    {due_ns:$due hot:$hot serial_ns:$serial state_ceiling_ns:$upper impossible:$witnesses}
}

def rows [file:path] {open $file}

def service [rows key:string] {
    $rows | group-by {|r| $r | get $key} | transpose value group | each {|s|
        let v = $s.group
        {
            key:$s.value cases:($v | length)
            mean:($v | where mean >= 32000 | length) ticket:($v | where ticket >= 32000 | length)
            merge:($v | where max >= 32000 | length) impossible:($v | where max < 0 | length)
            best_ns:($v | get max | math max) worst_ns:($v | get max | math min)
            timer:($v | where timer_mask > 0 | length)
        }
    }
}

def main [data:path out:path --auditor:path = 'target/release/mix-audit' --recorded] {
    assert (not ($out|path exists)) "use a fresh output directory"
    let raw = (open --raw $profile)
    let spec = ($raw|from json)
    let hash = ($raw|hash sha256)
    let plan = (open --raw $protocol)
    let follow = (open --raw $extension)
    assert (($plan | str contains $hash) and ($follow | str contains ($plan|hash sha256)))
    let old = (anchor ($data|path join roots cases.ndjson) $spec)
    let issued = (replay $data $auditor false)
    assert ($follow | str contains $issued.audit.timing_sha256)
    let transfer = (replay $data $auditor true)
    let cpu = (read-stage $data cpu | from json)
    check-gate $cpu $spec $hash
    let envelope = ($issued.timing.rows | each {|r| core $r})
    let extra = ($transfer.timing.rows | each {|r| core $r})
    let prices = ($issued.timing.rows | each {|r|
        $spec.retained_pb | each {|pb| charge $r $pb}
    } | flatten)
    let second = ($transfer.timing.rows | each {|r|
        $spec.retained_pb | each {|pb| charge $r $pb}
    } | flatten)
    let summary = {
        arms:(service $envelope arm) mixes:(service $envelope small)
        rates:($spec.rates_ns | each {|ns| {ns:$ns count:($envelope | where max >= $ns | length)}})
        timers:($spec.timers_ns | enumerate | each {|t|
            {timer:$t.item count:($envelope | where {|r| ($r.timer_mask bit-and (1 bit-shl $t.index)) != 0} | length)}
        })
        calendars:($spec.retained_pb | each {|pb|
            let r = ($prices | where pb == $pb)
            {pb:$pb fixed:($r|where joint_fixed|length) elastic:($r|where joint_elastic|length)
             shared:($r|where joint_shared|length) unit_only:($r|where unit_elastic and probe|length)}
        })
        discovery:(switches $issued.audit)
        transfer:(switches $transfer.audit)
        primary_joint:(combined $issued.audit $prices)
        fresh_joint:(combined $transfer.audit $second)
        critical:(critical $data)
    }
    let packet = ({
        schema:"qoredb-mix/evidence/v1" qualification_evidence:false
        plan_sha256:($plan|hash sha256) extension_sha256:($follow|hash sha256)
        profile:$spec previous:$old primary:$issued fresh:$transfer costs:$prices fresh_costs:$second
        gate:$cpu results:$summary
    } | to json -r)
    let sha = ($packet|hash sha256)
    if $recorded {
        let decision = (open docs/research/mix-017.json)
        assert ($decision.evidence_sha256 == $sha and $decision.change.plan_sha256 == ($plan | hash sha256)) "recorded packet changed"
    }
    mkdir $out
    $packet | save --raw ($out|path join packet.json)
    $envelope | to tsv | save --raw ($out|path join timing.tsv)
    $extra | to tsv | save --raw ($out|path join fresh.tsv)
    $prices | to tsv | save --raw ($out|path join costs.tsv)
    $second | to tsv | save --raw ($out|path join fresh-costs.tsv)
    print ({sha256:$sha results:$summary}|to json -r)
}
