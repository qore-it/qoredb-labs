#!/usr/bin/env nu
use std assert

def schedule [] {
    let arms = [Snapshot Replay Units]
    [0 16] | each {|n|
        [false true] | each {|s|
            let block = ($n // 8) + ($s | into int)
            0..2 | each {|i|
                {arm: ($arms | get (($i + $block) mod 3)), cold:$n, sparse:$s}
            }
        } | flatten
    } | flatten
}

def positive [v] {
    assert (($v | describe) == "int" and $v > 0) "expected a positive counter"
}

def framed [body] {
    4 + ($body | to json -r | str length --utf-8-bytes)
}

def reply [base s units] {
    framed {base:($base | update head $s.head) snap:$s applied:$units}
}

def identity [id:list] {
    assert (($id | length) == 16)
    $id | each {|b|
        assert ($b >= 0 and $b <= 255)
        $b | into binary --endian little | bytes at 0..0 | encode hex --lower
    } | str join
}

# Replay the exact digest inputs independently of the installed snapshots.
def chain [case] {
    let domain = $case.config.domain
    let cold = $case.cell.cold
    let seed = (identity $domain | hash sha256)
    mut heads = [{slot:0 policy:0 digest:$seed}]
    assert (($case.preimages | length) == $cold + 14)
    for text in $case.preimages {
        let pair = ($text | from json)
        let prior = ($heads | last)
        assert (($pair | length) == 2 and $pair.0 == $prior) "broken commitment chain"
        let cmd = $pair.1
        let req = $cmd.request
        let seq = $prior.slot + 1
        let rel = $seq - $cold
        let branch = if $rel in [5 7 10 13] {1} else if $rel in [6 11] {2} else {0}
        let base = if $rel in [3 4] {$cold + 1} else {$seq - 1}
        let id = if $rel <= 0 {$seq} else {100 + $rel}
        assert ($req.id == $id and $cmd.actor == $branch and $req.base.branch == $branch)
        assert ($req.base.policy == $prior.policy and $req.base.cut.domain == $domain)
        let pin = $req.base.cut
        assert ($pin.through == $base and $pin.group == $base and $pin.checkpoint == $base + 2)
        if $rel in [3 4] {
            let owner = $rel - 2
            assert ($req.action.Fork == {child:$owner owner:$owner})
        } else if $rel == 8 {
            assert ($req.action == {Policy:{Deny:[130 true]}})
        } else if $rel == 9 {
            assert ($req.action == {Policy:{Erase:129}})
        } else {
            let keys = match $rel {
                1 => [1 2], 2 => [1 129 130], 5 => [140], 6 => [1 131], 7 => [2],
                10 => [3 141], 11 => [1], 12 => [4 142], 13 => [5 143], 14 => [6 144],
                _ => [222]
            }
            assert (($req.action.Update | get key) == $keys)
        }
        let policy = if $rel in [8 9] {$seq} else {$prior.policy}
        $heads = ($heads | append {slot:$seq policy:$policy digest:($text | hash sha256)})
    }
    $heads | skip $cold
}

def snap [s head member term votes promises copied] {
    assert ($s.head == $head and $s.member == $member and $s.term == $term and $s.pending == null)
    positive $s.ledger
    positive $s.projection
    assert ($s.bodies == 0 and $s.work.body_bytes == 0 and $s.work.staged == 0)
    assert ($s.work.copied == $copied and $s.work.replayed == 0 and $s.work.promises == $promises)
    assert ($s.work.votes == $votes and $s.work.learned == $votes) "ineligible votes or missing decisions"
}

def voters [pair head ids term votes promises] {
    assert (($pair | length) == 2 and ($pair | get member) == $ids)
    for i in 0..1 {
        snap ($pair | get $i) $head ($ids | get $i) $term ($votes | get $i) ($promises | get $i) 0
    }
}

def step [s cfg n rel] {
    let count = if $rel in [8 9] {0} else if $rel == 11 {1} else {2}
    let expected = {store_id:$cfg.domain sequence:($n + $rel) events:$count}
    assert ($s.receipt == $expected)
    if $rel == 10 {
        assert ($s.retry == $expected)
    } else if $rel != 14 {
        assert ($s.retry == null)
    }
    positive $s.ack_us
    # Feed limits count examined groups, including empty policy pages.
    let expected_counts = match $rel {
        8 => [6 3 ($n + 2) (2 + ($n // 8)) 6 1]
        9 => [6 3 ($n + 2) (3 + ($n // 8)) 6 2]
        10 => [8 3 1 1 1 0]
        11 => [7 3 1 1 0 0]
        14 => { if $n == 0 { [95 45 20 11 6 8] } else { [95 46 100 21 6 8] } }
        _ => [8 3 1 1 0 0]
    }
    let found = [$s.points $s.pages $s.deliveries $s.feed_pages $s.refusals $s.redactions]
    assert ($found == $expected_counts) $"answer counts at ($rel): ($found) vs ($expected_counts)"
}

def membership [c h] {
    let n = $c.cell.cold
    let cfg = $c.config
    assert ($cfg.generation == 1 and $cfg.design == "Complete" and $cfg.placement == [10 20 30])
    assert ($c.switch.config == ($cfg | update generation 2))
    assert ($c.minority == "NoQuorum" and $c.setup.congested == "Limit")
    snap $c.setup.before $h.0 3 0 0 0 0
    if $n == 0 {assert ($c.base_bytes == 0)} else {positive $c.base_bytes}
    let seed = $n + 7
    let interrupted = $n + 10
    let last = $n + 13
    voters $c.initial $h.7 [1 2] 1 [$seed $seed] [1 1]
    let r = $c.recovery
    voters $r.survivors $h.10 [1 2] 1 [$interrupted $interrupted] [1 1]
    assert ($r.chosen == $h.10 and $r.lost_responses == 2 and $r.old_term_fenced)
    voters $c.donors $h.13 [1 2] 2 [$last $last] [2 2]
    snap $c.target $h.13 3 0 0 0 0
    assert ($c.switch.fenced == [true true])
    voters $c.switch.pair $h.13 [0 2] 1 [0 $last] [1 3]
    voters $c.final_pair $h.14 [0 2] 1 [1 ($last + 1)] [1 3]
    for i in 0..1 {
        let old = if $i == 0 {$c.target} else {$c.donors.1}
        let new = ($c.switch.pair | get $i)
        let end = ($c.final_pair | get $i)
        assert ($old.projection == $new.projection and $old.ledger < $new.ledger)
        assert ($new.projection < $end.projection and $new.ledger < $end.ledger)
    }
    let cuts = $c.cuts
    assert (($cuts | length) == 4 and $cuts.0.cut == $cuts.1.cut)
    let id = $cuts.0.cut.base.id
    assert ((identity $id) != (identity $cfg.domain))
    for i in 0..3 {
        let k = ($cuts | get $i)
        let w = $k.cut
        let start = ([0 0 7 11] | get $i)
        let stop = ([7 7 11 13] | get $i)
        let resume = ([0 2 7 11] | get $i)
        assert ($w.base == {config:$cfg id:$id head:($h | get $start)})
        assert ($w.lost == 0 and $w.through == ($h | get $stop) and $w.term == ([1 1 2 2] | get $i))
        snap $k.snapshot ($h | get $resume) 3 0 0 0 ([0 0 5 9] | get $i)
        assert ($k.bytes == (framed {Begin:$w}) + (reply $w.base $k.snapshot []))
    }
    assert ($cuts.1.snapshot.ledger == $c.rounds.1.target.ledger and $cuts.1.snapshot.projection == $c.rounds.1.target.projection)
    assert ($c.target.ledger == $c.rounds.7.target.ledger and $c.target.projection == $c.rounds.7.target.projection)
    step $c.finished $cfg $n 14
    assert ($c.finished.retry == $c.rounds.2.foreground.receipt) "retry differed after donor loss"
}

def verify [c] {
    let h = (chain $c)
    membership $c $h
    let cell = $c.cell
    let n = $cell.cold
    assert (($c.rounds | length) == 8 and ($c.killed | length) == 2)
    let killed = $c.rounds.1
    assert ($killed.confirmed_us <= $c.killed.0 and $c.killed.0 <= $killed.offered_us)
    assert ($killed.served_us <= $c.killed.1 and $c.killed.1 <= $c.rounds.2.sent_us)
    mut issued = [0 0 0 0 0 0 0]
    mut gap = 7
    mut previous = 0
    mut clock = 0
    mut images = 0
    mut cached = 0
    mut transferred = ($c.cuts | get bytes | math sum)
    mut os = $c.setup.before
    mut overlaps = 0
    mut concurrent_acks = 0
    for i in 0..7 {
        let r = ($c.rounds | get $i)
        let end = ([1 2 4 6 7 9 11 13] | get $i)
        let offer = ([8 9 10 11 0 12 13 0] | get $i)
        let installed = if $end <= 2 {$end} else {$end - 2}
        snap $r.target ($h | get $end) 3 0 0 0 $installed
        assert ($r.target.ledger > $os.ledger and $r.target.projection > $os.projection)
        $os = $r.target
        assert ($clock <= $r.sent_us and $r.sent_us <= $r.dispatch_us and $r.dispatch_us < $r.confirmed_us)
        $clock = $r.confirmed_us
        assert ($r.age_us == $r.confirmed_us - ($issued | get $previous))
        if $offer > 0 {
            step $r.foreground $c.config $n $offer
            assert ($r.offered_us >= $r.sent_us and $r.served_us >= $r.offered_us + $r.foreground.ack_us)
            assert ($r.offered_us < $r.replied_us and $r.replied_us <= $r.served_us)
            if $r.offered_us <= $r.confirmed_us {
                $gap = ([$gap (($issued | length) - $previous + 1)] | math max)
                if $r.dispatch_us <= $r.replied_us {
                    $overlaps += 1
                    if $r.replied_us <= $r.confirmed_us { $concurrent_acks += 1 }
                }
            }
            $issued = ($issued | append $r.offered_us)
            $clock = ([$clock $r.served_us] | math max)
        } else {
            assert ($r.offered_us == null and $r.served_us == null and $r.replied_us == null and $r.foreground == null)
        }
        assert ($r.tip == $n + ($issued | length) and $r.debt == $r.tip - $n - $end)
        assert (($r.applied | length) == $end - $previous)
        mut inputs = []
        mut payload = 0
        for a in $r.applied {
            $previous += 1
            let hit = $cell.sparse and $previous in [1 3 5 7]
            let image = $previous <= 7 and ($cell.arm == "Snapshot" or ($cell.arm == "Units" and $hit))
            assert ($a.head == ($h | get $previous) and $a.cached == $hit and $a.image == $image)
            let blocks = if $image {0} else {[0 1 2 0 0 1 2 1 0 0 2 1 2 2] | get $previous}
            assert ($a.blocks == $blocks)
            if $blocks > 0 {positive $a.built_bytes} else {assert ($a.built_bytes == 0)}
            positive $a.bytes
            positive $a.install_us
            assert ($a.bytes <= 1048576 and $a.install_us <= $r.confirmed_us - $r.sent_us)
            if $image { $images += 1 }
            if $hit { $cached += $a.bytes } else { $payload += $a.bytes - 4 }
            $inputs = ($inputs | append {slot:($n + $previous) image:$image piece:null})
        }
        let header = ({Copy:$inputs} | to json -r | str length --utf-8-bytes)
        assert ($r.request_bytes == 4 + $header + $payload) "wrong frame size"
        assert ($r.response_bytes == (reply $c.cuts.0.cut.base $r.target $r.applied))
        $transferred += $r.request_bytes + $r.response_bytes
    }
    let pieces = ($c.rounds | get applied | flatten)
    assert ($c.piece_bytes == ($pieces | get bytes | math sum) and $c.setup.cache_bytes == $cached)
    assert ($transferred == $c.transfer and $gap == $c.max_gap)
    positive $c.peer_bytes
    positive $c.setup_us
    positive $c.switch_us
    assert ($clock + $c.switch_us <= $c.elapsed_us)
    let steps = ($c.rounds | get foreground | compact | append $c.finished)
    let max_ack = ($steps | get ack_us | math max)
    let age = ($c.rounds | get age_us | math max)
    assert ($max_ack == $c.max_ack and $age == $c.max_age_us)
    let pass = ($gap <= 8 and $max_ack <= 250000 and $c.switch_us <= 2000000 and $c.elapsed_us <= 15000000
        and $age <= 15000000 and $transferred + $cached <= 33554432)
    assert ($c.pass == $pass) "timing or debt verdict"
    $cell | merge {
        pass:$pass, gap:$gap, age_us:$age, ack_us:$max_ack, switch_us:$c.switch_us, repair_us:$c.elapsed_us
        transfer:$transferred, peer_bytes:$c.peer_bytes, base_bytes:$c.base_bytes, cache_bytes:$cached
        pieces:$c.piece_bytes, images:$images, replayed:(13 - $images), overlaps:$overlaps, concurrent_acks:$concurrent_acks
        blocks:($pieces | get blocks | math sum), built_bytes:($pieces | get built_bytes | math sum)
        install_us:($pieces | get install_us | math sum), setup_us:$c.setup_us
        protected_frames:($c.setup.before.ledger + $c.setup.before.projection)
        replacement_frames:($c.switch.pair.0.ledger + $c.switch.pair.0.projection)
        points:($steps | get points | math sum), pages:($steps | get pages | math sum)
        deliveries:($steps | get deliveries | math sum), feed_pages:($steps | get feed_pages | math sum)
    }
}

def main [log: path, output: path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let lines = (open --raw $log | ansi strip | lines)
    assert ($lines | all {|s| $s !~ '^error: test failed' and ($s !~ '^test result:' or $s =~ '^test result: ok\.')})
    let rows = ($lines | where {|l| $l =~ '^live-(case|complete)'})
    assert (($rows | length) == 13 and $rows.12 == "live-complete: 12 cases")
    let raw = ($rows | drop 1 | each {|s|
        assert ($s | str starts-with 'live-case ')
        $s | str replace 'live-case ' ''
    })
    let cases = ($raw | each {from json})
    assert (($cases | get cell) == (schedule)) "missing, reordered or duplicated cell"
    let costs = ($cases | each {|c| verify $c})
    let body = (($raw | str join (char newline)) + (char newline))
    let digest = ($body | hash sha256)
    if $recorded {
        let decision = (open docs/research/live-010.json)
        assert ((open --raw docs/research/live-protocol.md | hash sha256) == $decision.change.plan_sha256)
        assert ($digest == $decision.evidence_sha256) "changed recorded evidence"
    }
    mkdir $output
    $body | save --raw ($output | path join cases.ndjson)
    $costs | to tsv | save --raw ($output | path join costs.tsv)
    print $"verified=12 passes=($costs | where pass | length) cases_sha256=($digest)"
    print $"max_gap=($costs | get gap | math max) max_switch_us=($costs | get switch_us | math max) max_repair_us=($costs | get repair_us | math max)"
    let misses = ($costs | where pass == false)
    if not ($misses | is-empty) {print ($misses | table)}
}
