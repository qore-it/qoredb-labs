#!/usr/bin/env nu
# Quorum 009 evidence: independent checks of one measured run.
# Usage: nu tools/quorum-evidence.nu <cargo-log> <fresh-output-directory>
# Frame deltas are stopped minus before, over both accepting voters.
use std assert

const footer = "quorum-complete: 24 cases"
const takeover_budget_us = 2000000
const repair_budget_us = 15000000
const write_budget_us = 250000
const transfer_budget = 256 * 1024 * 1024
const names = [views points pages feed_pages deliveries redactions refusals]

# The driver keeps the design order and rotates it after every boundary block.
def schedule [] {
    let designs = [Complete Detached Participant]
    let blocks = [
        {cold: 0, loss: Publisher, boundary: Accepted}
        {cold: 0, loss: Publisher, boundary: Applied}
        {cold: 0, loss: Payload, boundary: Accepted}
        {cold: 0, loss: Payload, boundary: Applied}
        {cold: 16, loss: Publisher, boundary: Accepted}
        {cold: 16, loss: Publisher, boundary: Applied}
        {cold: 16, loss: Payload, boundary: Accepted}
        {cold: 16, loss: Payload, boundary: Applied}
    ]
    $blocks | enumerate | each {|block|
        0..2 | each {|offset|
            let shift = (($block.index + $offset) mod 3)
            {
                design: ($designs | get $shift)
                cold: $block.item.cold
                loss: $block.item.loss
                boundary: $block.item.boundary
            }
        }
    } | flatten
}

# answers.rs calls plus the frozen interrupt: takeover 11 Accepted / 8 Applied,
# interrupted write 5 / 7, one healthy two-voter write 7.
def traffic-calls [boundary: string] {
    if $boundary == "Accepted" { {takeover: 11, interrupted: 5} } else { {takeover: 8, interrupted: 7} }
}

# Oracle counts from answers.rs; cold writes enlarge only the feed and page counts.
def oracle [cold: int] {
    let base = {views: 5, points: 95, redactions: 8, refusals: 13}
    if $cold == 0 {
        {
            checks: ($base | merge {pages: 41, feed_pages: 9, deliveries: 16})
            post: ($base | merge {pages: 42, feed_pages: 9, deliveries: 17})
        }
    } else {
        {
            checks: ($base | merge {pages: 41, feed_pages: 18, deliveries: 96})
            post: ($base | merge {pages: 43, feed_pages: 18, deliveries: 97})
        }
    }
}

def check-int [value: any, label: string] {
    assert ((($value) | describe) == "int") $"($label) is not an integer"
    assert ($value >= 0) $"($label) is negative"
}

def check-head [head: record, slot: int, policy: int, label: string] {
    check-int $head.slot $"($label).slot"
    check-int $head.policy $"($label).policy"
    assert (($head.digest | describe) == "string" and ($head.digest =~ '^[0-9a-f]{64}$')) $"($label).digest"
    assert ($head.slot == $slot) $"($label) slot ($head.slot) != ($slot)"
    assert ($head.policy == $policy) $"($label) policy ($head.policy) != ($policy)"
}

def check-snap [node: record, label: string] {
    assert ((($node.member) | describe) == "int") $"($label).member"
    check-int $node.term $"($label).term"
    check-int $node.ledger $"($label).ledger"
    check-int $node.bodies $"($label).bodies"
    check-int $node.projection $"($label).projection"
    check-head $node.head $node.head.slot $node.head.policy $label
}

def check-members [nodes: list, members: list<int>, label: string] {
    assert (($nodes | length) == ($members | length)) $"($label) arity"
    assert (($nodes | get member) == $members) $"($label) member identities ($nodes | get member) != ($members)"
}

def rising [before: record, after: record, label: string] {
    for key in [ledger bodies projection] {
        assert ((($after | get $key)) >= (($before | get $key))) $"($label): ($key) frame bytes fell"
    }
}

def verify-case [case: record, want: record, position: int] {
    let c = $case.cell
    assert ($c == $want) $"cell ($position) configuration ($c) != ($want)"
    for key in [takeover_us repair_us max_write wall_us] { check-int ($case | get $key) $"($position).($key)" }
    check-int $c.cold "cold"
    let n = $c.cold
    assert ($c.loss in [Publisher Payload]) "loss kind"
    assert ($c.boundary in [Accepted Applied]) "boundary"
    assert ($c.design in [Complete Detached Participant]) "design"
    let accepted = ($c.boundary == "Accepted")

    # Pre-interrupt: both accepting voters applied exactly n+9 decisions; the
    # policy write at slot n+9 is current.
    let before = $case.before
    check-members $before [0 1] "before"
    for node in $before { check-snap $node "before" }
    assert (($before | get term) == [1 1]) "before terms"
    assert ($before.0.head == $before.1.head) "before heads differ"
    for node in $before {
        check-head $node.head (9 + $n) (9 + $n) "before head"
        assert ($node.pending == null) "pre-interrupt state already has a tentative decision"
        assert ($node.work.promises == 1 and $node.work.replayed == 0 and $node.work.copied == 0) "before work"
        assert ($node.work.votes == (9 + $n) and $node.work.learned == (9 + $n)) "before accept counts"
    }

    let stopped = $case.stopped
    check-members $stopped [0 1] "stopped"
    for node in $stopped { check-snap $node "stopped" }
    assert (($stopped | get term) == [1 1]) "stopped terms"
    let slot = if $accepted { 9 + $n } else { 10 + $n }
    for node in $stopped { check-head $node.head $slot (9 + $n) "stopped head" }
    assert ($stopped.0.head == $stopped.1.head) "stopped heads differ"
    assert ($stopped.0.pending == $stopped.1.pending) "stopped pending differs"
    if $accepted {
        assert ($stopped.0.pending != null) "accepted boundary lost the accepted decision"
        check-head $stopped.0.pending (10 + $n) (9 + $n) "stopped pending"
        assert ($stopped.0.pending.digest != $stopped.0.head.digest) "pending reuses the applied digest"
        assert (($stopped | get projection) == ($before | get projection)) "accepted work was applied"
        assert (($stopped | get head) == ($before | get head)) "acceptance moved the applied head"
    } else {
        assert ($stopped.0.pending == null) "applied boundary left an accepted-only decision"
        for i in 0..1 {
            assert (($stopped | get $i | get projection) > ($before | get $i | get projection)) "applied work not visible"
            let now = ($stopped | get $i | get head)
            let was = ($before | get $i | get head)
            assert ($now.slot == $was.slot + 1) "applied boundary did not advance one position"
            assert ($now.digest != $was.digest) "applied boundary reused the predecessor digest"
        }
    }
    for node in $stopped {
        assert ($node.work.votes == (10 + $n)) "part of the joint write was not accepted"
        assert ($node.work.learned == (if $accepted { 9 + $n } else { 10 + $n })) "learned count at the boundary"
        assert ($node.work.replayed == 0 and $node.work.copied == 0 and $node.work.promises == 1) "stopped work"
    }
    for i in 0..1 { rising ($before | get $i) ($stopped | get $i) $"before->stopped ($i)" }
    if $c.design == "Complete" {
        for node in ($before | append $stopped | append $case.boot | append $case.ready | append $case.survivors | append $case.repaired | append $case.final_pair) {
            assert ($node.bodies == 0) "Complete arm kept a body store"
            assert ($node.work.body_bytes == 0 and $node.work.staged == 0 and $node.work.fetched == 0) "Complete arm did body work"
        }
    } else {
        let earlier = $n + (if $c.design == "Detached" {7} else {11})
        assert (($before | get work.staged) == [$earlier $earlier])
        for i in 0..1 {
            assert (($stopped | get $i | get bodies) > ($before | get $i | get bodies)) "joint bodies not durably staged"
            assert (($stopped | get $i | get work.staged) == $earlier + 2) "joint stage not counted"
            assert (($stopped | get $i | get work.body_bytes) > ($before | get $i | get work.body_bytes)) "joint body bytes not counted"
        }
    }

    # Crash/restart: the accepting voter keeps its tentative decision, the
    # excluded voter only replays its applied prefix to slot n+8.
    let boot = $case.boot
    check-members $boot [1 2] "boot"
    for node in $boot { check-snap $node "boot" }
    assert (($boot | get term) == [1 1]) "boot terms"
    check-head $boot.0.head $stopped.0.head.slot (9 + $n) "boot accepting voter"
    assert ($boot.0.head == $stopped.0.head) "restart changed the durable head"
    assert ($boot.0.pending == $stopped.0.pending) "restart changed the accepted decision"
    assert ($boot.0.work.replayed == 0 and $boot.0.work.copied == 0) "accepting voter replayed applied work"
    check-head $boot.1.head (8 + $n) (8 + $n) "boot lagging voter"
    assert ($boot.1.pending == null) "excluded voter holds the joint decision"
    assert ($boot.1.work.replayed == 1) "lagging voter did not replay its one missing decision"
    assert ($boot.1.head.slot == $boot.0.head.slot - (if $accepted { 1 } else { 2 })) "catch-up depth"

    # Takeover must adopt exactly the interrupted decision (pending if accepted,
    # applied head if applied) and count only the two available voters.
    let expected = if $accepted { $stopped.0.pending } else { $stopped.0.head }
    check-head $expected (10 + $n) (9 + $n) "takeover head"
    let calls = (traffic-calls $c.boundary)
    assert ($case.phase == $c.boundary) "barrier phase differs from the cell"
    assert ($case.takeover_traffic.calls == $calls.takeover) "takeover traffic calls"
    check-int $case.takeover_traffic.bytes "takeover traffic bytes"
    assert ($case.takeover_traffic.bytes > 0) "takeover sent no bytes"
    assert ($case.interrupted_traffic.calls == $calls.interrupted) "interrupted traffic calls"
    check-int $case.interrupted_traffic.bytes "interrupted traffic bytes"
    assert ($case.interrupted_traffic.bytes > 0) "interrupted write sent no bytes"

    # Ready survivors: same head, no tentative decision, a durable promise from
    # each of the two voters, the adopted value reproposed, and bounded catch-up.
    let ready = $case.ready
    check-members $ready [1 2] "ready"
    for node in $ready {
        check-snap $node "ready"
        assert ($node.head == $expected) "takeover did not adopt the interrupted decision"
        assert ($node.pending == null) "tentative decision survived takeover"
    }
    assert (($ready | get term) == [3 3]) "takeover terms are not fresh"
    assert (($ready | get work | get promises) == [1 2]) "fresh promise counts"
    let votes = if $accepted { [1 2] } else { [0 2] }
    assert (($ready | get work | get votes) == $votes) "takeover accept counts"
    assert (($ready | get work | get learned) == $votes) "takeover apply counts"
    let copies = if $accepted { [0 1] } else { [0 2] }
    assert (($ready | get work | get copied) == $copies) "catch-up copies"
    assert (($ready | get work | get replayed) == [0 1]) "replay counts"
    for node in $ready {
        assert (($node.work.learned + $node.work.replayed) <= 8) "catch-up exceeds the eight-decision tail"
    }
    rising $stopped.1 $ready.0 "stopped->ready member1"
    rising $boot.1 $ready.1 "boot->ready member2"
    # Only takeover may re-stage identical content: the accepting voter's body
    # frames must not grow again, and only an adopted value is re-staged.
    if $c.design != "Complete" {
        let other = if $c.design == "Detached" {2} else {3}
        assert ($ready.1.work.staged == $other)
        assert ($ready.0.bodies == $stopped.1.bodies) "takeover duplicated body frames instead of deduping"
        if $accepted {
            assert ($ready.0.work.staged == 2 and $ready.0.work.body_bytes > 0) "adopted value not re-staged"
        } else {
            assert ($ready.0.work.staged == 0 and $ready.0.work.body_bytes == 0) "applied head re-staged"
        }
    }

    # Exact retry returns the original receipt and allocates no new position.
    assert ($case.retry.sequence == (10 + $n)) "retry allocated another position"
    assert ($case.retry.events == 2) "joint write event count"
    assert ($case.retried == $case.retry) "exact retry changed its receipt"
    assert ($case.retry.store_id == $case.retried.store_id) "retry crossed a store scope"
    assert (($case.retry.store_id | length) == 16) "receipt store id width"
    assert (($case.retry.store_id | all {|byte| $byte >= 0 and $byte <= 255})) "receipt store id bytes"

    let survivors = $case.survivors
    check-members $survivors [1 2] "survivors"
    for node in $survivors {
        check-snap $node "survivors"
        assert ($node.pending == null) "survivor still holds a tentative decision"
    }
    assert (($survivors | get term) == [3 3]) "survivor terms"
    assert ($survivors.0.head == $survivors.1.head) "survivor commitments differ"
    check-head $survivors.0.head (11 + $n) (9 + $n) "survivor head"
    rising $ready.0 $survivors.0 "ready->survivors member1"
    rising $ready.1 $survivors.1 "ready->survivors member2"

    # Offline replacement: donor-verified head, the full store set for the arm,
    # and no dependence on the lost voter.
    let replacement = $case.replacement
    check-head $replacement.head $survivors.0.head.slot (9 + $n) "replacement head"
    assert ($replacement.head == $survivors.0.head) "replacement did not inherit the agreed head"
    let stores = if $c.design == "Complete" { 4 } else { 6 }
    assert ($replacement.stores == $stores) "replacement store set"
    check-int $replacement.bytes "replacement bytes"
    assert ($replacement.bytes > 0) "replacement transferred nothing"
    let config = $replacement.config
    assert ($config.generation == 2) "replacement generation"
    assert ($config.design == $c.design) "replacement changed the arm"
    assert ($config.placement == [0 1 2]) "replacement changed the placement"
    assert (($config.domain | length) == 16) "replacement domain width"
    assert ($case.retry.store_id == $config.domain) "receipt outside the replaced domain"

    let final = $case.final_pair
    check-members $final [0 2] "final pair"
    for node in $final { check-snap $node "final"; assert ($node.pending == null) "final state is tentative" }
    assert (($final | get term) == [1 1]) "replacement generation term"
    assert ($final.0.head == $final.1.head) "final commitments differ"
    check-head $final.0.head (12 + $n) (9 + $n) "final head"
    assert ($replacement.head.slot + 1 == $final.0.head.slot) "final write did not follow replacement"
    rising $survivors.1 $final.1 "survivors->final member2"

    # Ack ledger: eleven healthy writes, the reported maximum is the largest.
    let acks = $case.ack_us
    assert (($acks | length) == 11) "healthy write count"
    for ack in $acks { check-int $ack "ack_us" }
    assert ($case.max_write == ($acks | math max)) "max_write differs from the ack list"
    assert ($case.wall_us >= $case.max_write and $case.wall_us > 0) "wall time shorter than a write"

    let want_counts = (oracle $n)
    for key in $names {
        assert (($case.checks | get $key) == ($want_counts.checks | get $key)) $"checks.($key)"
        assert (($case.post | get $key) == ($want_counts.post | get $key)) $"post.($key)"
    }

    # Query telemetry excludes the separate minority probe.
    let replies = {|counts| [views points pages feed_pages refusals] | reduce --fold 0 {|key, total| $total + ($counts | get $key)}}
    assert ($case.refusals == [Unavailable NoQuorum {Rejected:Mismatch} NoQuorum NoQuorum]) "negative controls"
    let repaired = $case.repaired
    check-members $repaired [0 2] "repaired"
    for i in 0..1 {
        let node = ($repaired | get $i)
        let applied = ($final | get $i)
        let earlier = ($survivors | get $i)
        check-snap $node "repaired"
        assert ($node.head == $replacement.head and $node.pending == null and $node.term == 1)
        assert ($node.work.promises == 1 and $node.work.learned == 0 and $node.work.votes == 0)
        assert ($node.projection == $earlier.projection and $node.bodies == $earlier.bodies)
        rising $earlier $node "replacement"
        rising $node $applied "write on repaired pair"
        assert ($applied.work.votes == 1 and $applied.work.learned == 1 and $applied.projection > $node.projection)
    }
    let queries = $case.queries
    assert (($queries | length) == 2 and ($case.query_us | length) == 2)
    assert ($queries.0.calls == 3 * (do $replies $case.checks))
    assert ($queries.1.calls == 3 * (do $replies $case.post))
    for traffic in $queries {
        check-int $traffic.bytes "read bytes"
        assert ($traffic.bytes > 0)
    }
    for span in $case.query_us {
        check-int $span "query_us"
        assert ($span > 0 and $span <= $case.wall_us)
    }

    let passes = (($case.takeover_us <= $takeover_budget_us) and ($case.repair_us <= $repair_budget_us) and ($replacement.bytes <= $transfer_budget) and ($case.max_write <= $write_budget_us))
    assert ($passes == $case.pass) "computed budget verdict differs from the report"

    let total = {|x| $x.ledger + $x.bodies + $x.projection}
    let stopped_total = (do $total $stopped.0) + (do $total $stopped.1)
    let before_total = (do $total $before.0) + (do $total $before.1)
    let ledger_stored = $stopped.0.ledger + $stopped.1.ledger
    let body_stored = $stopped.0.bodies + $stopped.1.bodies
    let projection_stored = $stopped.0.projection + $stopped.1.projection
    let ledger_frames = $ledger_stored - ($before.0.ledger + $before.1.ledger)
    let body_frames = $body_stored - ($before.0.bodies + $before.1.bodies)
    let projection_frames = $projection_stored - ($before.0.projection + $before.1.projection)
    {
        design: $c.design, cold: $c.cold, loss: $c.loss, boundary: $c.boundary
        takeover_us: $case.takeover_us, repair_us: $case.repair_us
        transfer: $replacement.bytes, max_write: $case.max_write
        ledger_frames: $ledger_frames, body_frames: $body_frames
        projection_frames: $projection_frames, total_frames: ($stopped_total - $before_total)
        ledger_stored: $ledger_stored, body_stored: $body_stored
        projection_stored: $projection_stored, total_stored: $stopped_total
        read_bytes: ($queries | get bytes | math sum), read_calls: ($queries | get calls | math sum)
        stores: $replacement.stores
        takeover_calls: $case.takeover_traffic.calls, takeover_bytes: $case.takeover_traffic.bytes
        interrupted_calls: $case.interrupted_traffic.calls, interrupted_bytes: $case.interrupted_traffic.bytes
        healthy_calls: $case.healthy_traffic.calls, healthy_bytes: $case.healthy_traffic.bytes
        catchup_copied: ($ready | get work | get copied | math sum)
        ack_count: ($acks | length), final_slot: $final.0.head.slot, pass: $passes
    }
}

def main [log: path, output: path, --recorded] {
    assert (not ($output | path exists)) "use a fresh output directory"
    let text = ((open --raw $log) | ansi strip | str replace --all (char cr) "")
    assert (not ($text =~ '(?m)^error: test failed\b')) "a test suite failed"
    let results = ($text | parse -r '(?m)^test result: (?<status>\w+)\.')
    if not ($results | is-empty) {
        assert (($results | get status | all {|status| $status == "ok"})) "a test suite did not pass"
    }

    let lines = ($text | lines | enumerate)
    let found = ($lines | where {|line| $line.item | str starts-with "quorum-case "})
    let feet = ($lines | where {|line| ($line.item | str trim) == $footer})
    assert (($found | length) == 24) $"expected 24 quorum cases, found ($found | length)"
    assert (($feet | length) == 1) "expected exactly one completion marker"
    assert (($feet.0.index > ($found | last).index)) "completion marker before the final case"
    assert (($lines | where {|line| ($line.index > $feet.0.index) and ($line.item | str starts-with "quorum-case ")} | is-empty)) "case after completion marker"

    let raw = ($found | each {|line| $line.item | str replace --regex '^quorum-case ' ''})
    let rows = ($raw | each { from json })
    let want = (schedule)
    assert (($rows | get cell) == $want) "cell order, design rotation, cold/loss/boundary differ"
    let costs = ($rows | enumerate | each {|row| verify-case $row.item ($want | get $row.index) $row.index})
    let cases = ((($raw | str join (char newline))) + (char newline))
    if $recorded {
        let note = (open docs/research/quorum-009.json)
        assert ((open --raw docs/research/quorum-protocol.md | hash sha256) == $note.change.plan_sha256)
        assert (($cases | hash sha256) == $note.evidence_sha256) "changed quorum evidence"
    }
    mkdir $output
    $cases | save --raw ($output | path join "cases.ndjson")
    $costs | to tsv | save --raw ($output | path join "costs.tsv")

    let misses = ($costs | where {|row| not $row.pass})
    print $"cells=24 verified pass=($costs | where {|row| $row.pass} | length) reported_misses=($misses | length) cases_sha256=($cases | hash sha256)"
    print $"max_takeover_us=($costs | get takeover_us | math max) max_repair_us=($costs | get repair_us | math max) max_write_us=($costs | get max_write | math max) max_transfer_bytes=($costs | get transfer | math max)"
    if ($misses | length) > 0 {
        print "stored budget misses (kept as data, not failures):"
        print ($misses | select design cold loss boundary takeover_us repair_us transfer max_write | table)
    }
    print $"wrote ($output | path join 'cases.ndjson') and ($output | path join 'costs.tsv')"
}
