#!/usr/bin/env nu
use std assert
use serving-history.nu check-history

const interval = 125000
const limit = 2000000

export def natural [x] {
    assert (($x | describe) == "int" and $x >= 0) "invalid counter"
}

def framed [x] { 4 + ($x | to json -r | str length --utf-8-bytes) }

export def duration [row] {
    ([$limit $row.end] | math min) - ([$limit $row.start] | math min)
}

export def member [s id h term promises votes replayed copied protected:bool = false] {
    assert ($s.member == $id and $s.head == $h and $s.term == $term and $s.pending == null)
    assert ($s.work.promises == $promises and $s.work.votes == $votes and $s.work.learned == $votes)
    assert ($s.work.replayed == $replayed and $s.work.copied == $copied)
    for n in [$s.ledger $s.bodies $s.projection ...($s.work | values)] {natural $n}
    assert (($s.bodies > 0) == $protected)
    assert ($s.ledger > 0 and $s.projection > 0)
}

export def projection [p mode debt positions runs owners peak carried:bool = false] {
    let report = $p.projection
    let w = $report.work
    assert ($report.head == $p.snap.head and $report.mode == $mode)
    assert ($report.debt == $debt and $report.durable + $debt == $report.head.slot)
    for n in ($w | values) {natural $n}
    assert ($w.peak == $peak and $w.peak >= $debt and $w.peak <= 8)
    assert ($w.positions == $positions and $w.runs == $runs)
    let count = if $mode == Pipeline {$positions} else {$runs}
    assert ($w.catalog_commits == $count and $w.owner_commits == $owners) "physical publication count"
    assert ($w.catalog_us + $w.wait_us <= $w.install_us and $w.owners_us <= 2 * $w.install_us)
    assert ($w.examined >= $w.hits)
    if $peak == 0 {
        assert (($w | values | math sum) == 0)
    } else {
        assert ($w.peak_bytes > 0 and $w.build_us > 0 and ($w.learn_us == 0) == $carried)
    }
    if $count == 0 {
        assert ($w.install_us == 0 and $w.owners_us == 0 and $w.catalog_us == 0)
    } else {
        assert ($w.catalog_us > 0 and $w.owners_us > 0)
    }
}

export def states [c h --paired] {
    let protected = $paired and $c.cell.mode == "Frontier"
    let carried = $paired and $c.cell.mode in [Frontier Carry]
    let runs = if $paired {8} else {16}
    let peak = 64 // $runs
    let mode = if $paired {"Suffix"} else {$c.cell.mode}
    let deferred = $mode == "Suffix"
    let n = $c.cell.cold
    let early = $n + 5
    let base = $n + 7
    let final = $base + 64
    let restored = if $deferred {2} else {0}
    assert ($c.config.design == "Complete" and $c.config.generation == 1 and $c.config.placement == [10 20 30])
    assert ($c.stalled == (if $deferred and not $paired {"Limit"} else {null}))
    assert ($c.stale == {Rejected:Stale} and $c.refusals == [{Rejected:Mismatch} {Rejected:Stale} {Rejected:Stale}])
    assert ($c.retried == 17)
    for phase in [pending durable stopped opened base closed] {assert (($c | get $phase | length) == 3)}
    for id in 0..2 {
        let p = ($c.pending | get $id)
        let d = ($c.durable | get $id)
        let stop = ($c.stopped | get $id)
        let start = ($c.opened | get $id)
        let ready = ($c.base | get $id)
        let after = ($c.closed | get $id)
        for old in [$p $d] {member $old.snap $id ($h | get $early) 1 1 $early 0 0 $protected}
        member $stop.snap $id ($h | get $base) 1 1 $base 0 0 $protected
        member $start.snap $id ($h | get $base) 2 1 0 $restored 0 $protected
        member $after.snap $id ($h | get $final) 2 1 64 $restored 0 $protected
        if $protected {
            assert ($p.snap.bodies == $d.snap.bodies and $d.snap.bodies < $stop.snap.bodies)
            assert ($stop.snap.bodies == $start.snap.bodies and $start.snap.bodies < $after.snap.bodies)
        }
        assert ($p.snap.ledger == $d.snap.ledger and $d.snap.ledger < $stop.snap.ledger)
        assert ($start.snap.ledger > $stop.snap.ledger and $ready == $start)
        assert ($after.snap.ledger > $start.snap.ledger and $after.snap.projection > $start.snap.projection)
        if $deferred {
            projection $p $mode 4 0 0 0 4
            projection $stop $mode 2 4 1 2 4
            assert ($p.snap.projection < $d.snap.projection and $d.snap.projection == $stop.snap.projection)
            assert ($start.snap.projection > $stop.snap.projection)
        } else {
            projection $p $mode 0 4 1 2 4
            projection $stop $mode 0 6 3 4 4
            assert ($p.snap.projection == $d.snap.projection and $d.snap.projection < $stop.snap.projection)
            assert ($stop.snap.projection == $start.snap.projection)
        }
        projection $d $mode 0 4 1 2 4
        projection $start $mode 0 0 0 0 0
        projection $after $mode 0 64 $runs (2 * $runs) $peak $carried
    }
    let sw = $c.switch
    assert ($sw.config == ($c.config | update generation 2))
    assert (($sw.pair | length) == 2 and ($c.pair | length) == 2 and $sw.elapsed_us > 0)
    member $sw.learner 3 ($h | get $final) 0 0 0 0 $final $protected
    for i in 0..1 {
        let pre = ($sw.pair | get $i)
        let end = ($c.pair | get $i)
        let copied = if $i == 0 {$final} else {0}
        let old = if $i == 0 {$sw.learner} else {$c.closed.2.snap}
        member $pre (2 * $i) ($h | get $final) 1 (1 + $i) (64 * $i) ($restored * $i) $copied $protected
        member $end.snap (2 * $i) ($h | last) 1 (1 + $i) (64 * $i + 1) ($restored * $i) $copied $protected
        if $protected {assert ($old.bodies == $pre.bodies and $pre.bodies < $end.snap.bodies)}
        assert ($old.projection == $pre.projection and $pre.projection < $end.snap.projection)
        assert ($old.ledger < $pre.ledger and $pre.ledger < $end.snap.ledger)
        let count = $runs * $i + 1
        projection $end $mode 0 (64 * $i + 1) $count (2 * $count) (1 + ($peak - 1) * $i) $carried
    }
}

export def copies [c h] {
    let id = $c.seed.0.window.base.id
    let base = $c.cell.cold + 7
    assert (($id | length) == 16 and $id != $c.config.domain)
    assert ($id | all {|n| $n >= 0 and $n <= 255})
    assert (($c.seed | length) == (($base + 3) // 4))
    let dummy = ('x' | fill -w 64 -c x)
    mut last = 0
    let runs = ($c.seed | append ($c.jobs | get copy))
    for r in $runs {
        let through = if $last < $base {[$base ($last + 4)] | math min} else {$last + 4}
        assert ($r.before == ($h | get $last) and $r.through == ($h | get $through))
        assert ($r.window == {base:{config:$c.config head:$r.before id:$id} through:$r.through term:2 lost:0})
        let bytes = ($last..<$through | each {|k|
            let pair = ($c.preimages | get $k | from json)
            let record = {prior:$pair.0 command:$pair.1 votes:[0 1]}
            {source:1 window:$dummy record:$record image:null checksum:$dummy} | to json -r | str length --utf-8-bytes
        })
        assert ($r.sizes == $bytes and ($bytes | math max) <= 1048576) "changed command length"
        assert ($r.bytes == (framed $r.window) + ($bytes | math sum) + 4 * ($bytes | length))
        $last = $through
    }
    assert ($last == $base + 64)
}

def clocks [c] {
    assert (($c.calls | length) == 16 and ($c.jobs | length) == 16)
    mut sent = 0
    mut finished = 0
    mut installed = 0
    mut pressure = 0
    for i in 0..15 {
        let a = ($c.calls | get $i)
        let m = ($c.jobs | get $i)
        for t in [$a.offer.due $a.offer.sent $a.start $a.submitted $a.ack $a.end $m.start $m.end] {natural $t}
        assert ($a.offer.ordinal == $i and $a.offer.due == $i * $interval)
        assert ($a.offer.sent >= $sent and $a.offer.sent >= $a.offer.due and $a.start >= $a.offer.sent)
        assert ($a.start >= $finished and $a.submitted >= $a.start and $a.ack > $a.submitted and $a.end >= $a.ack)
        assert ($m.start >= $a.end and $m.start >= $installed and $m.end > $m.start)
        if $a.pressure {
            assert ($i > 0 and $c.cell.mode == "Suffix" and $a.submitted >= $installed)
            $pressure += 1
        }
        assert (($m.flush | length) == 3)
        for t in $m.flush {natural $t; assert ($t <= $m.end - $m.start)}
        assert ($a.step.batch.work == {probes:2 hits:0 edges:1 levels:0 workers:0})
        $sent = $a.offer.sent
        $finished = $a.end
        $installed = $m.end
    }
    assert ($c.active_us >= $limit and $c.active_us >= $installed and $c.resumed >= $c.active_us + $c.switch.elapsed_us)
    assert ($c.traffic.calls == 864 + $pressure * 32 and $c.traffic.bytes > 0)
    for times in [$c.traffic.occupied $c.traffic.voting $c.traffic.donor] {assert (($times | length) == 3)}
    assert ($c.traffic.donor.0 == 0 and $c.traffic.donor.1 > 0 and $c.traffic.donor.2 > 0)
    let completed = ($c.calls | where end <= $limit | length)
    let confirmed = ($c.jobs | where end <= $limit | length)
    let late = ($c.calls | each {|t| $t.offer.sent - $t.offer.due} | math max)
    let close = ($c.calls | each {|t| $t.ack - $t.submitted} | math max)
    let reply = ($c.calls | each {|t| $t.ack - $t.offer.due} | math max)
    let foreground = ($c.calls | each {|t| duration $t} | math sum)
    let maintenance = ($c.jobs | each {|t| duration $t} | math sum)
    let drain = $c.resumed - $limit
    let pass = ($completed == 16 and $confirmed >= 15 and $late <= 20000 and $close <= 40000
        and $reply <= 250000 and $foreground <= 1600000 and $maintenance <= 1600000 and $drain <= 2000000)
    let measured = {
        completed:$completed installed:$confirmed close_us:$close reply_us:$reply late_us:$late
        foreground_us:$foreground maintenance_us:$maintenance drain_us:$drain pass:$pass
    }
    assert ($c.screen == $measured) "clock or budget mismatch"
    $measured | merge {pressure:$pressure}
}

def verify [c] {
    let h = (check-history $c)
    states $c $h
    copies $c $h
    let verdict = (clocks $c)
    let work = ($c.closed | get projection.work)
    let occupancy = (0..2 | each {|i|
        let server = ($c.traffic.occupied | get $i)
        let vote = ($c.traffic.voting | get $i)
        let donor = ($c.traffic.donor | get $i)
        let flush = ($c.jobs | each {|j| $j.flush | get $i} | math sum)
        let w = ($work | get $i)
        for t in [$server $vote $donor] {natural $t}
        let busy = $server + $donor + $flush
        assert ($vote > 0 and $server >= $vote + $w.build_us + $w.learn_us)
        assert ($busy <= $c.active_us and $busy >= $w.install_us + $w.learn_us + $w.build_us + $vote)
        $busy
    })
    let delta = {|k| ($c.closed | get snap | get $k | math sum) - ($c.base | get snap | get $k | math sum)}
    let close = ($c.calls | each {|a| $a.ack - $a.submitted} | math sum)
    $c.cell | merge $verdict | merge {
        sum_close_us:$close checks_us:($c.calls | each {|a| $a.end - $a.ack} | math sum)
        switch_us:$c.switch.elapsed_us worker_max_us:($occupancy | math max)
        voter_us:($c.traffic.voting | math sum) donor_us:($c.traffic.donor | math sum)
        catalog:($work | get catalog_commits | math sum) owners:($work | get owner_commits | math sum)
        catalog_us:($work | get catalog_us | math sum) owners_us:($work | get owners_us | math sum)
        wait_us:($work | get wait_us | math sum) install_us:($work | get install_us | math sum)
        learn_us:($work | get learn_us | math sum) build_us:($work | get build_us | math sum)
        hits:($work | get hits | math sum) examined:($work | get examined | math sum)
        peak_bytes:($work | get peak_bytes | math max)
        projection_frames:(do $delta projection) ledger_frames:(do $delta ledger)
        peer_bytes:$c.traffic.bytes copy_bytes:($c.jobs | get copy.bytes | math sum)
        points:$c.post.points pages:$c.post.pages feeds:$c.post.feeds deliveries:$c.post.deliveries
    }
}

def main [log:path, output:path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let lines = (open --raw $log | ansi strip | lines)
    assert ($lines | all {|s| $s !~ '^error: test failed' and ($s !~ '^test result:' or $s =~ '^test result: ok\.')})
    let found = ($lines | where {|s| $s =~ '^serving-(case|complete)'})
    assert (($found | length) == 13 and $found.12 == "serving-complete: 12 cases")
    let raw = ($found | drop 1 | each {|s|
        assert ($s | str starts-with 'serving-case ')
        $s | str replace 'serving-case ' ''
    })
    let costs = ($raw | enumerate | each {|row|
        let c = ($row.item | from json)
        let block = $row.index // 3
        let arm = ([Pipeline Grouped Suffix] | get (($row.index + $block) mod 3))
        assert ($c.cell == {cold:(8 * ($block // 2)) hot:(($block mod 2) == 0) mode:$arm}) "cell schedule"
        verify $c
    })
    let body = (($raw | str join (char newline)) + (char newline))
    let sha = ($body | hash sha256)
    if $recorded {
        let note = (open docs/research/serving-013.json)
        assert ((open --raw docs/research/serving-protocol.md | hash sha256) == $note.change.plan_sha256)
        assert ($sha == $note.evidence_sha256) "changed recorded evidence"
    }
    mkdir $output
    $body | save --raw ($output | path join cases.ndjson)
    $costs | to tsv | save --raw ($output | path join costs.tsv)
    print $"verified=12 passes=($costs | where pass | length) cases_sha256=($sha)"
    print ($costs | select mode cold hot pass completed installed pressure close_us reply_us | table)
}
