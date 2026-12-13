#!/usr/bin/env nu
use std assert
use serving-history.nu check-history
use serving-evidence.nu [natural duration member states copies]
use closure-crash.nu [check-crash proof-bytes]

const horizon = 2000000
const modes = [Recorded Overlap Frontier Carry]

def clocks [c] {
    assert (($c.calls | length) == 16 and ($c.jobs | length) == 16 and ($c.grants | length) == 8)
    mut prior = 0
    mut sent = 0
    mut pressure = 0
    mut finished = 0
    for i in 0..15 {
        let a = ($c.calls | get $i)
        let o = $a.offer
        let due = if $c.cell.burst {($i // 2) * 250000} else {$i * 125000}
        for t in [$o.due $o.sent $a.start $a.submitted $a.ack $a.end] {natural $t}
        assert ($o.ordinal == $i and $o.due == $due and $o.sent >= $sent and $o.sent >= $due)
        assert ($a.start >= $prior and $a.start >= $o.sent and $a.submitted >= $a.start)
        assert ($a.ack > $a.submitted and $a.end >= $a.ack)
        assert ($a.step.batch.work == {probes:2 hits:0 edges:1 levels:0 workers:0})
        assert (($a.pressure | describe) == "bool")
        if $a.pressure {
            assert ($i > 0 and ($i mod 2) == 0 and $a.start < $finished and $a.submitted >= $finished)
            $pressure += 1
        }
        if ($i mod 2) == 1 {
            let g = ($c.grants | get ($i // 2))
            let left = ($c.jobs | get ($i - 1))
            let right = ($c.jobs | get $i)
            for t in [$g.start $g.end ...$g.flush $left.start $left.end $right.start $right.end] {natural $t}
            assert ($g.start >= $a.end and $g.start >= $finished and $left.start >= $g.start)
            assert ($left.start < $left.end and $left.end <= $right.start and $right.start < $right.end)
            assert ($right.end <= $g.end and ($g.flush | length) == 3)
            assert ($g.flush | all {|t| $t <= $g.end - $g.start})
            $finished = $g.end
        }
        $sent = $o.sent
        $prior = $a.end
    }
    for n in [$c.active_us $c.resumed $c.switch.elapsed_us $c.traffic.calls $c.traffic.bytes] {natural $n}
    assert ($c.active_us >= $horizon and $c.active_us >= $finished)
    assert ($c.resumed >= $c.active_us + $c.switch.elapsed_us)
    assert ($c.traffic.calls == 864 + $pressure * 32 and $c.traffic.bytes > 0)
    for series in [$c.traffic.occupied $c.traffic.voting $c.traffic.learning $c.traffic.donor] {
        assert (($series | length) == 3)
        for n in $series {natural $n}
    }
    assert ($c.traffic.donor.0 == 0 and $c.traffic.donor.1 > 0 and $c.traffic.donor.2 > 0)
    let completed = ($c.calls | where end <= $horizon | length)
    let installed = ($c.grants | where end <= $horizon | length)
    let close = ($c.calls | each {|a| $a.ack - $a.submitted})
    let max = ($close | math max)
    let reply = ($c.calls | each {|a| $a.ack - $a.offer.due} | math max)
    let late = ($c.calls | each {|a| $a.offer.sent - $a.offer.due} | math max)
    let front = ($c.calls | each {|a| duration $a} | math sum)
    let maintenance = ($c.grants | each {|a| duration $a} | math sum)
    let drain = $c.resumed - $horizon
    let pass = ($completed == 16 and $installed >= 7 and $max <= 40000 and $reply <= 250000
        and $late <= 20000 and $front <= 1600000 and $maintenance <= 1600000
        and $drain <= $horizon and $c.crash.elapsed_us <= $horizon)
    let screen = {
        completed:$completed installed:$installed close_us:$max reply_us:$reply late_us:$late
        foreground_us:$front maintenance_us:$maintenance drain_us:$drain pass:$pass
    }
    assert ($screen == $c.screen) "clock or budget mismatch"
    $screen | merge {
        pressure:$pressure sum_close_us:($close | math sum) within:($close | where {|t| $t <= 40000} | length)
        queue_us:($c.calls | each {|a| $a.start - $a.offer.due} | math sum)
        checks_us:($c.calls | each {|a| $a.end - $a.ack} | math sum)
        switch_us:$c.switch.elapsed_us takeover_us:$c.crash.elapsed_us
        copy_us:($c.jobs | each {|a| $a.end - $a.start} | math sum)
        maintenance_total_us:($c.grants | each {|a| $a.end - $a.start} | math sum)
    }
}

def proof [p mode h n settled] {
    let w = $p.work
    for t in ($w | values) {natural $t}
    let carried = $mode in [Frontier Carry]
    let debt = if $carried and not $settled {4} else {0}
    let base = 15 + 4 * $n - $debt
    let size = if $carried {proof-bytes $h (15 + 4 * ($n - 1))} else {0}
    assert ($p.policy == $mode and $p.durable == ($h | get $base) and $p.debt == $debt)
    assert ($p.bytes == (if $settled {0} else {$size}) and $w.peak_bytes == $size)
    let seals = if not $carried {0} else if $settled {8} else {($n - 1) // 2}
    let learned = if $carried {0} else {$n}
    assert ($w.seals == $seals and $w.folds == (if $carried {$n // 2} else {0}))
    assert ($w.held == $n - $learned and $w.learn_writes == $learned)
    assert ($w.ledger_writes == $n + $seals + $learned and $w.ledger_us > 0)
    if $mode == Frontier {
        assert ($w.body_writes == $n and $w.body_us > 0)
    } else {
        assert ($w.body_writes == 0 and $w.body_us == 0)
    }
    if $mode != Overlap {assert ($w.overlap_us == 0)}
}

def duties [c h] {
    assert (($c.settled | length) == 3)
    for a in $c.calls {
        assert (($a.proofs | length) == 3)
        for p in $a.proofs {proof $p $c.cell.mode $h ($a.offer.ordinal + 1) false}
    }
    0..2 | each {|id|
        let s = ($c.settled | get $id)
        proof $s $c.cell.mode $h 16 true
        let d = $s.work
        let w = ($c.closed | get $id | get projection.work)
        let steps = ($c.calls | each {|a| $a.proofs | get $id | get work} | append $d)
        for pair in ($steps | window 2) {
            for k in ($d | columns) {assert (($pair.1 | get $k) >= ($pair.0 | get $k))}
        }
        let v = ($c.traffic.voting | get $id)
        let learn = ($c.traffic.learning | get $id)
        let peer = ($c.traffic.occupied | get $id)
        let donor = ($c.traffic.donor | get $id)
        let flush = ($c.grants | each {|g| $g.flush | get $id} | math sum)
        let busy = $peer + $donor + $flush
        assert ($v > 0 and $learn > 0 and $peer >= $v + $learn and $busy <= $c.active_us)
        assert ($learn >= $w.learn_us and $learn >= $w.build_us)
        assert ($d.overlap_us <= $learn and $learn + $d.overlap_us >= $w.build_us + $w.learn_us)
        assert ($v + $learn + $flush >= $d.ledger_us + $d.body_us + $w.install_us)
        assert ($v + $flush >= $d.body_us and $busy >= $w.install_us + $learn)
        {busy:$busy vote:$v close:($v + $learn) flush:$flush}
    }
}

def learner [c h] {
    let protected = $c.cell.mode == Frontier
    let start = $c.seeded.0
    let end = $c.switch.learner
    member $start 3 $h.15 0 0 0 0 15 $protected
    let before = $c.seeded.1
    let after = $c.copied
    for k in ($before | columns) {assert (($before | get $k) <= ($after | get $k))}
    for stage in [[4 $before] [20 $after]] {
        let w = $stage.1
        for n in ($w | values) {natural $n}
        assert ($w.ledger_us > 0 and $w.ledger_writes == 2 * $stage.0)
        assert ($w.body_writes == (if $protected {$stage.0} else {0}) and ($w.body_us > 0) == $protected)
        assert (($w | reject ledger_us ledger_writes body_us body_writes | values | math sum) == 0)
    }
    assert ($start.ledger < $end.ledger and $start.projection < $end.projection)
    assert (($start.bodies < $end.bodies) == $protected)
    {
        learner_ledger:($end.ledger - $start.ledger) learner_body:($end.bodies - $start.bodies)
        learner_projection:($end.projection - $start.projection)
        learner_writes:($after.body_writes + $after.ledger_writes - $before.ledger_writes - $before.body_writes)
        learner_us:($after.ledger_us + $after.body_us - $before.ledger_us - $before.body_us)
    }
}

def useful [c] {
    let rows = ($c.calls | each {|a|
        let start = $a.step.base
        let put = ($start..<($start + 4) | each {|i|
            let cmd = ($c.preimages | get $i | from json | get 1.request.action.Checked)
            if $cmd.verdict != Committed {return 0}
            $cmd.input.writes | each {|w| $w.edit.Put | str length --utf-8-bytes} | math sum
        } | math sum)
        let copy = ($c.jobs | get $a.offer.ordinal | get end)
        {bytes:$put ack:$a.ack copy:$copy gap:($copy - $a.ack)}
    })
    let acked = ($rows | where ack <= $horizon)
    let protected = ($rows | where copy <= $horizon)
    let waiting = ($acked | where copy > $horizon)
    {
        offered:($c.calls | where offer.sent <= $horizon | length)
        submitted:($c.calls | where submitted <= $horizon | length)
        acked:($acked | length) copied:($protected | length)
        payload:($rows | get bytes | math sum) acknowledged_bytes:($acked | get -o bytes | default [] | append 0 | math sum)
        protected_bytes:($protected | get -o bytes | default [] | append 0 | math sum)
        max_gap_us:($rows | get gap | math max)
        oldest_us:(if ($waiting | is-empty) {0} else {$horizon - $waiting.0.ack})
    }
}

export def verify [c] {
    check-crash $c
    let timing = (clocks $c)
    let h = (check-history ($c | reject crash))
    states $c $h --paired
    copies $c $h
    let costs = (duties $c $h)
    let spare = (learner $c $h)
    assert ($timing.copy_us >= $spare.learner_us)
    let w = ($c.closed | get projection.work)
    let d = ($c.settled | get work)
    let delta = {|k| ($c.closed | get snap | get $k | math sum) - ($c.base | get snap | get $k | math sum)}
    $c.cell | merge $timing | merge $spare | merge (useful $c) | merge {
        worker_max_us:($costs | get busy | math max) close_max_us:($costs | get close | math max)
        vote_max_us:($costs | get vote | math max) flush_us:($costs | get flush | math sum)
        voter_us:($c.traffic.voting | math sum) learning_us:($c.traffic.learning | math sum)
        donor_us:($c.traffic.donor | math sum) peer_bytes:$c.traffic.bytes copy_bytes:($c.jobs | get copy.bytes | math sum)
        catalog:($w | get catalog_commits | math sum) owners:($w | get owner_commits | math sum)
        install_us:($w | get install_us | math sum) learn_us:($w | get learn_us | math sum)
        build_us:($w | get build_us | math sum) overlap_us:($d | get overlap_us | math sum)
        hits:($w | get hits | math sum) examined:($w | get examined | math sum)
        peak_bytes:($w | get peak_bytes | math max) proof_bytes:($d | get peak_bytes | math max)
        ledger_writes:($d | get ledger_writes | math sum) body_writes:($d | get body_writes | math sum)
        ledger_us:($d | get ledger_us | math sum) body_us:($d | get body_us | math sum)
        folds:($d | get folds | math sum) seals:($d | get seals | math sum)
        projection_frames:(do $delta projection) ledger_frames:(do $delta ledger) body_frames:(do $delta bodies)
        points:$c.post.points pages:$c.post.pages feeds:$c.post.feeds deliveries:$c.post.deliveries
    }
}

export def schedule [lines: list] {
    assert ($lines | all {|s| $s !~ '^error: test failed' and ($s !~ '^test result:' or $s =~ '^test result: ok\.')})
    let found = ($lines | where {|s| $s =~ '^closure-(case|complete)'})
    assert (($found | length) == 17 and $found.16 == "closure-complete: 16 cases")
    $found | drop 1 | enumerate | each {|l|
        assert ($l.item | str starts-with "closure-case ")
        let raw = ($l.item | str replace 'closure-case ' '')
        let block = $l.index // 4
        let arm = ($modes | get (($l.index + $block) mod 4))
        let spec = {mode:$arm cold:8 burst:($block >= 2) hot:(($block mod 2) == 0)}
        assert (($raw | from json | get cell) == $spec) "cell schedule"
        $raw
    }
}

def main [log:path, output:path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let raw = (schedule (open --raw $log | ansi strip | lines))
    let costs = ($raw | each {|s| verify ($s | from json)})
    let body = (($raw | str join (char newline)) + (char newline))
    let sha = ($body | hash sha256)
    if $recorded {
        let note = (open docs/research/closure-014.json)
        assert ((open --raw docs/research/closure-protocol.md | hash sha256) == $note.change.plan_sha256)
        assert ($sha == $note.evidence_sha256) "changed recorded evidence"
    }
    mkdir $output
    $body | save --raw ($output | path join cases.ndjson)
    $costs | to tsv | save --raw ($output | path join costs.tsv)
    print $"verified=16 passes=($costs | where pass | length) cases_sha256=($sha)"
    print ($costs | select mode burst hot pass completed installed pressure close_us reply_us | table)
}
