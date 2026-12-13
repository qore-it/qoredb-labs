#!/usr/bin/env nu
use std assert
use interactive-history.nu check-history

def positive [v] {
    assert (($v | describe) == "int" and $v > 0)
}

def snap [s head member term promises votes learned copied pending] {
    assert ($s.member == $member and $s.term == $term and $s.head == $head and $s.pending == $pending)
    assert ($s.work.promises == $promises and $s.work.votes == $votes and $s.work.learned == $learned)
    assert ($s.work.copied == $copied and $s.work.replayed == 0 and $s.bodies == 0 and $s.work.staged == 0)
    positive $s.ledger
    positive $s.projection
}

def voters [c h] {
    let r = $c.recovery
    let early = $c.boundary == "Accepted"
    let base = $c.cold + 2
    let before = $base + 21
    let through = $before + 4
    let end = $through + 3
    let stopped = if $early {$before} else {$through}
    let pending = if $early { $h | get $through } else {null}
    let adopted = if $early {4} else {0}
    assert ($c.config.generation == 1 and $c.config.design == "Complete" and $c.config.placement == [10 20 30])
    assert ($r.boundary == $c.boundary and $r.fenced and $r.recovered == ($h | get $through))
    assert ($c.refusals == [{Rejected:Conflict} {Rejected:Stale} {Rejected:Mismatch}])
    for pair in [$r.reopened $r.elected $c.switch.pair $c.final_pair] {
        assert (($pair | length) == 2)
    }
    for all in [$c.initial $r.before $r.stopped] { assert (($all | length) == 3) }
    for i in 0..2 {
        let first = ($c.initial | get $i)
        let last = ($r.before | get $i)
        let interrupted = ($r.stopped | get $i)
        snap $first ($h | get $base) $i 1 1 $base $base 0 null
        snap $last ($h | get $before) $i 1 1 $before $before 0 null
        snap $interrupted ($h | get $stopped) $i 1 1 $through $stopped 0 $pending
        assert ($last.ledger > $first.ledger and $last.projection > $first.projection)
        assert ($interrupted.ledger > $last.ledger)
        if $early {
            assert ($interrupted.projection == $last.projection)
        } else {
            assert ($interrupted.projection > $last.projection)
        }
    }
    let s = $c.switch
    snap $s.learner $r.recovered 3 0 0 0 0 $through null
    assert ($s.config == ($c.config | update generation 2) and $s.fenced and $s.replay_probes == 31)
    for i in 0..1 {
        let old = ($r.stopped | get ($i + 1))
        let restart = ($r.reopened | get $i)
        let chosen = ($r.elected | get $i)
        snap $restart ($h | get $stopped) ($i + 1) 1 0 0 0 0 $pending
        assert ($restart.ledger == $old.ledger and $restart.projection == $old.projection)
        snap $chosen $r.recovered ($i + 1) 2 1 $adopted $adopted 0 null
        assert ($chosen.ledger > $restart.ledger)
        assert (($chosen.projection > $restart.projection) == $early and $chosen.projection >= $restart.projection)
        let from = if $i == 0 {$s.learner} else {$chosen}
        let switched = ($s.pair | get $i)
        let final = ($c.final_pair | get $i)
        let votes = $adopted * $i
        snap $switched $r.recovered (2 * $i) 1 (1 + $i) $votes $votes $from.work.copied null
        snap $final ($h | get $end) (2 * $i) 1 (1 + $i) ($votes + 3) ($votes + 3) $from.work.copied null
        assert ($switched.projection == $from.projection and $switched.ledger > $from.ledger)
        assert ($final.ledger > $switched.ledger and $final.projection > $switched.projection)
    }
    let cuts = (1..(($through + 3) // 4) | each {|n| $h | get ([$through ($n * 4)] | math min)})
    assert ($s.runs == $cuts) "mixed learner prefixes"
    let dummy = ('a' | fill -w 64 -c a)
    mut total = 0
    mut prior = $h.0
    for stop in $cuts {
        let w = {base:{config:$c.config id:[] head:$prior} through:$stop term:2 lost:0}
        $total += 4 + ($w | to json -r | str length)
        for slot in ($prior.slot + 1)..$stop.slot {
            let pair = ($c.preimages | get ($slot - 1) | from json)
            let record = {prior:$pair.0 command:$pair.1 votes:[0 1]}
            let p = {source:1 window:$dummy record:$record image:null checksum:$dummy}
            $total += 4 + ($p | to json -r | str length)
        }
        $prior = $stop
    }
    # Unlogged target nonce: 16 decimal bytes and 15 separators per window.
    let extra = $s.transfer - $total
    let windows = ($cuts | length)
    assert ($extra mod $windows == 0 and ($extra // $windows) in 31..63)
}

def probes [input] {
    let reads = ($input.reads | each {|r| {branch:$input.base.branch key:$r.key select:$r.select}})
    $reads | append ($input.unique | each {|k| {branch:$input.base.branch key:$k select:Latest}})
}

def work [group mode index early] {
    let t = $group.traffic
    let expected = if $index < 6 {3} else {2}
    let missed = $index == 5
    let unanswered = $early and $missed
    assert ($t.staged == $expected and $t.discarded == (if $missed {3} else {0}))
    assert ($t.calls == (if $unanswered {7} else {3 * $expected + 1}))
    positive $t.bytes
    positive $t.plan_us
    assert ($t.plan_us <= $group.finished - $group.submitted)
    let inputs = ($group.clients | get ticket.input | where {|q| $q.base.policy == $group.before.policy})
    let keys = ($inputs | each {|q| probes $q} | flatten)
    let total = ($keys | length)
    let shared = ($keys | uniq | length)
    let scalar = ($inputs | each {|q| probes $q | uniq | length} | math sum)
    let p = $t.plan
    assert ($p.probes == (if $mode == "Serial" {$total} else {$shared}))
    assert ($p.hits == $total - $p.probes and $t.voter_probes == $expected * $shared)
    assert ($t.application_probes == (if $unanswered {0} else {$expected * $scalar}))
    mut scheduled = []
    mut edges = 0
    for q in $inputs {
        let observed = (probes $q | get key)
        let deps = ($scheduled | where {|w|
            $w.branch == $q.base.branch and ($w.writes | any {|k| $k in $observed})
        })
        $edges += ($deps | length)
        let level = if ($deps | is-empty) {1} else {1 + ($deps | get level | math max)}
        $scheduled = ($scheduled | append {branch:$q.base.branch writes:($q.writes | get key) level:$level})
    }
    assert ($p.edges == $edges)
    if $mode == "Parallel" {
        let widths = ($scheduled | group-by level | values | each {length})
        assert ($p.levels == ($widths | length) and $p.workers >= 1 and $p.workers <= ($widths | math max))
    } else {
        assert ($p.levels == 0 and $p.workers == 0)
    }
    let zero = {edges:0 probes:0 hits:0 levels:0 workers:0}
    assert ($group.batch.work == (if $missed {$zero} else {$p}))
    assert ($group.batch.reused | all {|v| $v == $missed})
}

def verify [c] {
    let h = (check-history $c)
    voters $c $h
    assert (($c.cohorts | length) == 9 and ($c.retried | length) == 6)
    mut last = 0
    mut healthy = []
    for g in ($c.cohorts | enumerate) {
        let item = $g.item
        let n = if $g.index < 6 {4} else {1}
        let slot = $c.cold + ([2 6 10 14 19 23 27 28 29] | get $g.index)
        assert ($item.before == ($h | get $slot) and $item.after == ($h | get ($slot + $n)))
        assert (($item.clients | length) == $n and ($item.batch.reused | length) == $n)
        for client in $item.clients {
            assert ($client.begin >= $last and $client.begin <= $item.submitted)
        }
        assert ($item.submitted < $item.finished and $item.finished <= $c.wall_us)
        work $item $c.mode $g.index ($c.boundary == "Accepted")
        if $g.index != 5 {
            $healthy = ($healthy | append ($item.finished - $item.submitted))
        } else {
            assert ($item.finished - $item.submitted >= $c.recovery.elapsed_us)
        }
        $last = $item.finished
    }
    let close = ($healthy | math max)
    let takeover = $c.recovery.elapsed_us
    let barrier = $c.switch.elapsed_us
    positive $takeover
    positive $barrier
    assert ($c.cohorts.6.submitted - $c.cohorts.5.finished >= $barrier)
    let pass = $close <= 250000 and $takeover <= 2000000 and $barrier <= 2000000
    assert ($close == $c.max_close and $pass == $c.pass) "operating verdict disagrees with the clocks"
    let phases = ($c.cohorts | slice 0..4)
    let traffic = ($phases | get traffic)
    let frames = {|name| ($c.recovery.before | get $name | math sum) - ($c.initial | get $name | math sum)}
    let planner = ($traffic | get plan.probes | math sum)
    let voters = ($traffic | get voter_probes | math sum)
    let apply = ($traffic | get application_probes | math sum)
    let outcomes = ($c.cohorts | get batch.outcomes | flatten | get verdict)
    let writes = ($outcomes | where {|v| $v == Committed} | length)
    let readonly = ($outcomes | where {|v| $v == ReadOnly} | length)
    {
        mode:$c.mode cold:$c.cold boundary:$c.boundary pass:$pass
        writes:$writes readonly:$readonly aborts:(27 - $writes - $readonly)
        planner:$planner hits:($traffic | get plan.hits | math sum) edges:($traffic | get plan.edges | math sum)
        voters:$voters apply:$apply all_probes:($planner + $voters + $apply)
        plan_us:($traffic | get plan_us | math sum)
        close_us:($phases | each {|g| $g.finished - $g.submitted} | math sum)
        close_bytes:($traffic | get bytes | math sum)
        ledger_frames:(do $frames ledger) projection_frames:(do $frames projection)
        max_close:$close takeover_us:$takeover switch_us:$barrier
        replacement_bytes:$c.switch.transfer
        points:($c.survivors.points + $c.post.points) pages:($c.survivors.pages + $c.post.pages)
        feed_pages:($c.survivors.feed_pages + $c.post.feed_pages)
    }
}

def main [log:path, output:path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let lines = (open --raw $log | ansi strip | lines)
    assert ($lines | all {|s| $s !~ '^error: test failed' and ($s !~ '^test result:' or $s =~ '^test result: ok\.')})
    let found = ($lines | where {|s| $s =~ '^interactive-(case|complete)'})
    assert (($found | length) == 13 and $found.12 == "interactive-complete: 12 cases")
    let raw = ($found | drop 1 | each {|s|
        assert ($s | str starts-with 'interactive-case ')
        $s | str replace 'interactive-case ' ''
    })
    let costs = ($raw | enumerate | each {|row|
        let c = ($row.item | from json)
        let block = $row.index // 3
        assert ($c.cold == ($block // 2) * 8 and $c.boundary == ([Accepted Applied] | get ($block mod 2)))
        assert ($c.mode == ([Serial Ordered Parallel] | get (($block + $row.index) mod 3)))
        verify $c
    })
    let cases = (($raw | str join (char newline)) + (char newline))
    let sha = ($cases | hash sha256)
    if $recorded {
        let note = (open docs/research/interactive-012.json)
        assert ((open --raw docs/research/interactive-protocol.md | hash sha256) == $note.change.plan_sha256)
        assert ($sha == $note.evidence_sha256) "changed recorded evidence"
    }
    mkdir $output
    $cases | save --raw ($output | path join cases.ndjson)
    $costs | to tsv | save --raw ($output | path join costs.tsv)
    print $"verified=12 passes=($costs | where pass | length) cases_sha256=($sha)"
    print ($costs | select mode cold boundary pass planner all_probes close_us max_close | table)
}
