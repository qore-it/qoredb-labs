#!/usr/bin/env nu
# Reconstruct demand, confirmation debt and both worker clocks from the raw cases.
use std assert
use protection-chain.nu check-history

const epoch = 125000
const limit = 4000000

def natural [n] {
    assert (($n | describe) == "int" and $n >= 0)
}

def frames [s] { $s.ledger + $s.bodies + $s.projection }

def occupied [a b] {
    ([$b $limit] | math min) - ([$a $limit] | math min)
}

def snap [s h id term votes promises copies] {
    assert ($s.member == $id and $s.head == $h and $s.pending == null and $s.term == $term)
    assert ($s.work.votes == $votes and $s.work.learned == $votes and $s.work.promises == $promises)
    assert ($s.work.replayed == 0 and $s.work.copied == $copies)
    for n in [$s.ledger $s.projection $s.bodies] {natural $n}
    assert ($s.ledger > 0 and $s.projection > 0)
}

def voters [c h] {
    let cfg = $c.config
    assert ($cfg.generation == 1 and $cfg.design == "Complete" and $cfg.placement == [10 20 30])
    assert ($c.switched.config == ($cfg | update generation 2) and $c.switched.fenced == [true true])
    let r = $c.recovery
    assert ($r.old_term_fenced and $r.lost_responses == 2 and $r.chosen == $h.27)
    for pair in [$c.initial $r.survivors $c.donors $c.switched.pair $c.final_pair] {
        assert (($pair | length) == 2)
    }
    snap $c.empty $h.0 3 0 0 0 0
    assert ($c.empty.bodies == 0)
    let resumed = $c.ticks.7.head.slot
    let copied = 72 - $resumed
    snap $c.reopened ($h | get $resumed) 3 0 0 0 0
    snap $c.ready $h.72 3 0 0 0 $copied
    for i in 0..1 {
        let id = $i + 1
        let initial = ($c.initial | get $i)
        let before = ($r.survivors | get $i)
        let donor = ($c.donors | get $i)
        snap $initial $h.8 $id 1 8 1 0
        snap $before $h.27 $id 1 27 1 0
        snap $donor $h.72 $id 2 72 2 0
        assert ($initial.bodies == 0 and $before.bodies == 0 and $donor.bodies == 0)
        assert ($initial.ledger < $before.ledger and $before.ledger < $donor.ledger)
        assert ($initial.projection < $before.projection and $before.projection < $donor.projection)
        let source = if $i == 0 {$c.ready} else {$donor}
        let active = ($c.switched.pair | get $i)
        let final = ($c.final_pair | get $i)
        snap $active $h.72 (2 * $i) 1 (72 * $i) (1 + 2 * $i) $source.work.copied
        snap $final $h.73 (2 * $i) 1 (1 + 72 * $i) (1 + 2 * $i) $source.work.copied
        assert ($source.projection == $active.projection and $active.projection < $final.projection)
        assert ($source.bodies == $active.bodies and $active.bodies == $final.bodies)
        assert ($source.ledger < $active.ledger and $active.ledger < $final.ledger)
    }
}

def arrivals [c] {
    let full = $c.load == "Overload"
    let count = if $full {8} else {2}
    let spacing = match $c.load { Steady => 62500, Burst => 0, Overload => 15625 }
    assert (($c.offers | length) == 32 * $count and ($c.replies | length) == 64)
    assert (($c.lost | length) == 2 and $c.replies.15.end <= $c.lost.0 and $c.lost.0 < $c.lost.1 and $c.lost.1 <= $c.replies.16.start)
    mut foreground = (occupied $c.lost.0 $c.lost.1)
    mut ready = 0
    mut issued = 0
    mut begin = 0
    mut accepted = 0
    mut late = 0
    mut latencies = []
    for e in ($c.offers | enumerate) {
        let o = $e.item
        let expected = $epoch * ($e.index // $count) + $spacing * ($e.index mod $count)
        natural $o.emitted
        assert ($o.due == $expected and $o.emitted >= $expected and $o.emitted >= $issued) "source clock"
        $issued = $o.emitted
        $late = ([$late ($issued - $expected)] | math max)
        if $full and ($e.index mod 4) != 0 {
            assert ($o.ordinal == null and $o.refusal == "Limit") "overload was not refused"
            continue
        }
        let r = ($c.replies | get $accepted)
        $accepted += 1
        assert ($o.ordinal == $accepted and $o.refusal == null)
        for v in [$r.start $r.ack $r.end] {natural $v}
        assert ($r.start >= $issued and $r.start >= $ready and $r.ack > $r.start and $r.ack <= $r.end)
        $ready = $r.end
        $begin = ([$begin ($r.start - $o.due)] | math max)
        $latencies = ($latencies | append ($r.ack - $o.due))
        $foreground += (occupied $r.start $r.end)
    }
    assert ($accepted == 64 and $ready <= $c.active_us and $issued <= $c.active_us)
    {late:$late latency:($latencies | math max) queue_us:$begin foreground_us:$foreground}
}

def units [c] {
    let hash = ('a' | fill -w 64 -c 'a')
    $c.preimages | drop 1 | each {|s|
        let pair = ($s | from json)
        let record = {prior:$pair.0 command:$pair.1 votes:[1 2]}
        let piece = {source:1 window:$hash record:$record image:null checksum:$hash}
        let writes = ($pair.1.request.action.Update? | default [])
        let blocks = ($writes | each {|w| $w.key // 8} | uniq | length)
        {blocks:$blocks bytes:($piece | to json -r | str length --utf-8-bytes)}
    }
}

def grant [g prior h c id pieces] {
    natural $g.start
    natural $g.end
    assert ($g.start <= $g.end)
    let before = $prior.head.slot
    let n = ($g.sizes | length)
    if $g.action != Installed {
        assert ($n == 0 and $g.window == null and $g.window_bytes == 0 and $g.blocks == 0)
        assert (($g | select head ledger bodies projection) == ($prior | select head ledger bodies projection))
        return
    }
    assert ($n >= 1 and $n <= 4 and $before + $n <= 72)
    let w = $g.window
    assert ($w.base == {config:$c.config id:$id head:$prior.head} and $w.lost == 0)
    assert ($w.through == $g.head and $g.head == ($h | get ($before + $n)))
    assert ($w.term in [1 2])
    if $w.term == 1 {assert ($g.head.slot <= 27)}
    assert ($g.window_bytes == 4 + ($w | to json -r | str length --utf-8-bytes))
    let slice = ($pieces | slice $before..<($before + $n))
    assert (($slice | get bytes) == $g.sizes and ($slice | get blocks | math sum) == $g.blocks)
    assert (($g.sizes | math max) <= 1048576)
    assert ($g.ledger > $prior.ledger and $g.projection > $prior.projection)
    if $c.arm == Striped {
        assert ($g.bodies > $prior.bodies)
    } else { assert ($g.bodies == 0) }
}

def repair [c h] {
    assert (($c.seed | length) == 2 and ($c.ticks | length) == 32 and ($c.drain | length) <= 16)
    let id = $c.seed.0.window.base.id
    assert (($id | length) == 16 and $id != $c.config.domain and ($id | all {|v| $v >= 0 and $v <= 255}))
    let pieces = (units $c)
    mut prior = $c.empty
    mut last = 0
    for seed in $c.seed {
        grant $seed $prior $h $c $id $pieces
        assert ($seed.start >= $last and $seed.end <= $c.setup_us and $seed.window.term == 1)
        assert (($seed.sizes | length) == 4)
        $last = $seed.end
        $prior = $seed
    }
    $last = 0
    mut busy = 0
    for row in ($c.ticks | enumerate) {
        let g = $row.item
        let i = $row.index
        let offset = if $i == 8 {0} else {100000}
        assert ($g.start >= $last and $g.start >= $i * $epoch + $offset)
        $last = $g.end
        $busy += (occupied $g.start $g.end)
        let periodic = $i < 8 and $c.arm != Follow
        grant $g $prior $h $c $id $pieces
        if $i in [8 9 10] {
            assert ($g.action == Suspended)
        } else if $g.action == Expired {
            assert ($g.end >= ($i + 1) * $epoch)
        } else if $periodic and $i < 3 {
            assert ($g.action == Quiet)
        } else {
            assert ($g.start < ($i + 1) * $epoch)
            let cap = if $periodic {16} else {72}
            let possible = 8 + ($c.replies | where {|r| $r.start <= $g.end} | length)
            let known = 8 + ($c.replies | where {|r| $r.ack < $g.start} | length)
            let floor = ([$known $cap ($prior.head.slot + 4)] | math min)
            assert ($g.head.slot <= $possible and $g.head.slot <= $cap)
            if $g.action == TermChange {
                assert ($g.end >= $c.replies.18.start and $g.start <= $c.replies.18.ack)
            } else {
                assert ($g.action in [Installed Idle] and $g.head.slot >= $floor)
                if $g.action == Installed {
                    if $g.end < $c.replies.18.start {assert ($g.window.term == 1)}
                    if $g.start > $c.replies.18.ack {assert ($g.window.term == 2)}
                }
            }
        }
        $prior = $g
    }
    assert ($last <= $c.active_us and $c.active_us >= $limit)
    $last = $c.active_us
    mut due = $limit
    for g in $c.drain {
        assert ($g.start >= $last and $g.start >= $due and $g.action == Installed and $g.window.term == 2)
        grant $g $prior $h $c $id $pieces
        $prior = $g
        $last = $g.end
        $due = $g.start + $epoch
    }
    assert ($last <= $c.barrier and $c.barrier < $c.resumed)
    for pair in [[$c.ticks.7 $c.reopened] [$prior $c.ready]] {
        assert (($pair.0 | select ledger bodies projection head) == ($pair.1 | select ledger bodies projection head))
    }
    $busy
}

def exposure [c] {
    let acks = ($c.replies | get ack)
    let applied = ($c.ticks | each {|g|
        $g.sizes | each {|_| $g.end}
    } | flatten)
    let debt = (1..32 | each {|i|
        let bound = $epoch * $i
        let acked = ($acks | where {|t| $t <= $bound} | length)
        let copied = ($applied | where {|t| $t <= $bound} | length)
        [0 ($acked - $copied)] | math max
    })
    mut peak = 0
    mut age = 0
    for item in ($acks | enumerate) {
        if $item.item > $limit {break}
        let covered = ($applied | where {|at| $at <= $item.item} | length)
        let installed = ($applied | get -o $item.index | default $limit)
        let end = ([$limit $installed] | math min)
        $age = ([$age ($end - $item.item)] | math max)
        $peak = ([$peak ($item.index + 1 - $covered)] | math max)
    }
    {peak:$peak age:$age debt:$debt}
}

def verify [c] {
    let h = (check-history $c)
    voters $c $h
    let a = (arrivals $c)
    let repair = (repair $c $h)
    let x = (exposure $c)
    let done = ($c.replies | where end <= $limit | length)
    let offered = ($c.offers | length)
    let drain = $c.resumed - $limit
    let stable = ($x.debt | skip 24 | where {|d| $d <= 2} | length)
    let pass = ($done == 64 and $a.late <= 20000 and $a.latency <= 250000
        and $a.foreground_us <= 3200000 and $repair <= 3200000
        and $x.peak <= 20 and $x.age <= 1500000 and $x.debt.31 <= 2 and $stable >= 6 and $drain <= 2000000)
    let expected = ($a | reject queue_us | merge $x | merge {
        offered:$offered admitted:64 refused:($offered - 64) completed:$done
        repair_us:$repair drain_switch_us:$drain pass:$pass
    })
    assert ($c.screen == $expected) $"mismatched protection screen for ($c.arm) ($c.load)"
    let grants = ($c.ticks | append $c.drain)
    let runs = ($grants | where action == Installed)
    let warm = ($c.ticks | where {|g| $g.end <= $c.lost.0})
    let active = ($c.ticks | where {|g| $g.end <= $limit})
    let answers = ($c.replies | get answer)
    let held = ($warm | get sizes | flatten | length)
    let base = $c.seed.1
    let previous = ($warm | last | default $base)
    let cycle = ($runs | each {|g| $g.end - $g.start} | math sum)
    let charge = ($runs | each {|g| $g.window_bytes + ($g.sizes | math sum)} | math sum)
    assert ($c.peer_bytes > 0)
    {arm:$c.arm load:$c.load} | merge ($expected | reject debt) | merge {
        switch_us:($c.resumed - $c.barrier), queue_us:$a.queue_us, at_loss:(16 - $held)
        active_copies:($active | get sizes | flatten | length), final_debt:$x.debt.31, stable:$stable
        refresh:$held, refresh_us:($warm | each {|g| $g.end - $g.start} | math sum)
        runs:($runs | length), copy_us:$cycle, transfer:$charge, peer_bytes:$c.peer_bytes
        base_frames:(frames $base), refresh_frames:((frames $previous) - (frames $base))
        ledger:($c.ready.ledger - $base.ledger), bodies:($c.ready.bodies - $base.bodies)
        projection:($c.ready.projection - $base.projection), total:((frames $c.ready) - (frames $base))
        blocks:($runs | get blocks | math sum), points:($answers | get points | math sum)
        pages:($answers | get pages | math sum), feed_pages:($answers | get feed_pages | math sum)
        deliveries:($answers | get deliveries | math sum), commands:($answers | get payload_bytes | math sum)
    }
}

def main [log:path, output:path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let lines = (open --raw $log | ansi strip | lines)
    assert ($lines | all {|s| $s !~ '^error: test failed' and ($s !~ '^test result:' or $s =~ '^test result: ok\.')})
    let rows = ($lines | where {|l| $l =~ '^protection-(case|complete)'})
    assert (($rows | length) == 10 and $rows.9 == "protection-complete: 9 cases")
    let raw = ($rows | drop 1 | each {|s|
        assert ($s | str starts-with 'protection-case ')
        $s | str replace 'protection-case ' ''
    })
    let cases = ($raw | each {from json})
    assert (($cases | get arm) == [Follow Periodic Striped Periodic Striped Follow Striped Follow Periodic])
    assert (($cases | get load) == [Steady Steady Steady Burst Burst Burst Overload Overload Overload])
    let costs = ($cases | each {|c| verify $c})
    let body = (($raw | str join (char newline)) + (char newline))
    let digest = ($body | hash sha256)
    if $recorded {
        let note = (open docs/research/protection-011.json)
        assert ((open --raw docs/research/protection-protocol.md | hash sha256) == $note.change.plan_sha256)
        assert ($digest == $note.evidence_sha256) "changed recorded evidence"
    }
    mkdir $output
    $body | save --raw ($output | path join cases.ndjson)
    $costs | to tsv | save --raw ($output | path join costs.tsv)
    print $"verified=9 passes=($costs | where pass | length) cases_sha256=($digest)"
    print ($costs | select arm load pass completed peak final_debt age latency foreground_us repair_us | table)
}
