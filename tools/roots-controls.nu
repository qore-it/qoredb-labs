#!/usr/bin/env nu
use std assert
use roots-evidence.nu [schedule verify interrupted]

def must-fail [name check] {
    let error = (try {do $check | ignore; null} catch {|e| $e.msg})
    assert ($error != null) $"accepted alteration: ($name)"
    {name:$name error:$error}
}

def main [log:path] {
    let lines = (open --raw $log | lines | where {|l| $l =~ '^roots-'})
    let data = (schedule $lines)
    let pairs = ($data | slice 1..6 | each {|l| $l | from json})
    let rows = ($data | skip 7 | each {|l| $l | from json})
    let a = ($rows | where cell.width == 32 and cell.mode == Grants and cell.useful == 1000 and cell.layout == Full | first)
    let b = ($rows | where cell.width == 32 and cell.mode == Ordered and cell.useful == 500 and cell.layout == Tail | first)
    let controls = [
        [name change];
        [placement {|r| $r | update spec $b.spec}]
        [pack {|r| $r | update body ($r.body | str replace 'red red red' 'red red RED')}]
        [posting {|r| $r | update body ($r.body | str replace '"red":' '"Red":')}]
        [candidate {|r| $r | update worker.manifest $b.worker.manifest}]
        [wrong-domain {|r| $r | update first.domain $b.first.domain}]
        [erasure {|r| $r | update first.policy 0}]
        [late-cut {|r| $r | update first.through 6}]
        [authorization {|r| $r | update takeover.head.policy 0}]
        [vote-selection {|r| $r | update worker.publication.threshold 5}]
        [body-size {|r| $r | update worker.publication.cost.body_bytes 5}]
        [index-size {|r| $r | update worker.publication.cost.index_bytes 0}]
        [useful {|r| $r | update worker.publication.cost.useful_bytes 30000}]
        [unread {|r| $r | update worker.publication.verified.1 0}]
        [learned-one {|r| $r | update worker.publication.applied.indexes 4}]
        [receipt {|r| $r | update worker.reply.2.events 1}]
        [retry-abort {|r| $r | update worker.reply.2.verdict Commit}]
        [readonly {|r| $r | update worker.reply.3.verdict Commit}]
        [missing-ack {|r| $r | update worker.reply null}]
        [false-pressure {|r| $r | update worker.publication.waves.0.elapsed_us 0}]
        [no-commit {|r| $r | update worker.publication.waves.0.work.0.durable_ns 0}]
        [request {|r| $r | update worker.publication.waves.0.work.2.bytes 1}]
        [duplicate-vote {|r| $r | update worker.publication.waves.0.work.2.member 1}]
        [positive {|r| $r | update takeover.interval.positive 511}]
        [loss-cover {|r| $r | update takeover.interval.missing 448}]
        [floor {|r| $r | update takeover.interval.lower 24}]
        [too-far {|r| $r | update takeover.interval.upper 40}]
        [unsealed {|r| $r | update takeover.seals.mask 0}]
        [unbound {|r| $r | update takeover.pack $b.takeover.pack}]
        [unpaid {|r| $r | update recovery_io.rchar 0}]
        [lookup {|r| $r | update reads.bodies ($r.reads.bodies - 1)}]
        [short-index {|r| $r | update takeover.applied.index_bytes 2}]
        [stale-seal {|r| $r | update takeover.seals.work.1.sequence 1}]
        [owner-stamp {|r| $r | update depleted $r.sealed}]
        [audit-points {|r| $r | update audit.points 0}]
        [audit-ranges {|r| $r | update audit.ranges 0}]
        [audit-ranks {|r| $r | update audit.ranks 0}]
        [audit-feed {|r| $r | update audit.feeds 0}]
        [audit-skip {|r| $r | update audit.cuts 31}]
        [audit-retry {|r| $r | update audit.retries 0}]
        [audit-private {|r| $r | update audit.forks 0}]
        [both-digests {|r| $r | update audit.digest $b.audit.digest | update audit.expected_digest $b.audit.digest}]
        [cost {|r| $r | update screen.budget_us 32000}]
        [screen {|r| $r | update screen.capacity (not $r.screen.capacity)}]
        [optimism {|r| $r | update screen.required_us 0}]
        [clock {|r| $r | update ready_us 0}]
    ]
    verify $a | ignore
    verify $b | ignore
    interrupted 2 $pairs.2
    let failing = ($controls | each {|c|
        let altered = (do $c.change $a)
        assert ($altered != $a) $"unchanged control: ($c.name)"
        must-fail $c.name {|| verify $altered}
    } | append [
        (must-fail dropped {|| schedule ($lines | skip 1)})
        (must-fail footer {|| schedule ($lines | drop 1)})
        (must-fail duplicate {|| schedule ($lines | append $lines.3)})
        (must-fail failed {|| schedule ($lines | append 'test result: FAILED.')})
        (must-fail order {|| schedule ($lines | update 7 $lines.8 | update 8 $lines.7)})
        (must-fail unexpected-ack {|| verify ($b | update worker.reply $a.worker.reply)})
        (must-fail ninth {|| verify ($b | update takeover.interval.charge 9)})
        (must-fail no-replay {|| verify ($b | update takeover.applied.replayed 0)})
        (must-fail hidden {|| interrupted 2 ($pairs.2 | update delivered.1 63)})
        (must-fail lost-proof {|| interrupted 2 ($pairs.2 | update results.1.interval.lower 0)})
        (must-fail drift {|| interrupted 2 ($pairs.2 | update results.0.head $a.first | update results.1.head $a.first)})
    ])
    let late = ($a | update ready_us ($a.ready_us + 2000001) | update screen.ready false)
    let checked = (verify $late)
    assert (not $checked.ready and $checked.ready_us == $late.ready_us)
    print ($failing | to nuon)
    print $"rejected=($failing | length) honest_miss=1"
}
