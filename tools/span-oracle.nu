#!/usr/bin/env nu
# Span 028 replay: eight positions share one authorized base cut.
use std assert
use domain-oracle.nu [effects visible]
use capacity-oracle.nu [answer tail inventory policy receipts decisions validate]

const SPAN_PREFIX = 24
const SPAN_WIDTH = 8
const SPAN_LEG = 4
const SPAN_TAIL = 8

def span-branch [id:int] { if (($id mod 3) == 2) {1 + ($id mod 2)} else {0} }

def span-end [pairs:int] { $SPAN_PREFIX + $SPAN_WIDTH * $pairs }

# Two probes per pair: an intermediate leg after four, then the strict cut.
def span-through [id:int] {
    $SPAN_PREFIX + $SPAN_WIDTH * ($id // 2) + (if (($id mod 2) == 0) {$SPAN_LEG} else {$SPAN_WIDTH})
}

export def probes [offers:list] {
    $offers | each {|o|[$o.pair.intermediate $o.trace]} | flatten | enumerate | rename id trace
}

export def heads [start:record log:list] {
    mut predecessor = $start
    mut windows = []
    for event in ($log | skip 24 | drop 8) {
        let r = $event.intent.request
        let input = {actor:$event.intent.actor id:$r.id base:$r.base reads:[] spans:[] writes:$r.action.Update unique:[]}
        let command = $event.intent | update request.action {Checked:{input:$input verdict:$event.verdict}}
        let digest = [$predecessor $command] | to json -r | hash sha256
        $predecessor = {slot:($predecessor.slot + 1) digest:$digest policy:0}
        if $predecessor.slot mod 4 == 0 {$windows = $windows | append $predecessor}
    }
    $windows
}

# Same fields as capacity-oracle logical, for a two-probe-per-pair history.
export def logical [log:list probes:list pairs:int] {
    assert ($pairs > 0) $"span pair count ($pairs)"
    let start = $SPAN_PREFIX
    let end = (span-end $pairs)
    assert (($log | length) == $end + $SPAN_TAIL) "span history length"
    assert (($probes | length) == 2 * $pairs) "span probe count"
    let records = (effects $log --last-mixed $end --stride $SPAN_WIDTH)
    tail $log $end
    let facts = (inventory $log $records)
    let applied = (policy $log)
    validate $log $end
    mut traces = []
    for probe in ($probes | enumerate) {
        let id = $probe.index
        assert ($probe.item.id == $id) $"span probe order ($id)"
        let got = (answer $records $id (span-through $id))
        assert ($got.branch == (span-branch $id)) $"span branch ($id)"
        assert ($got == $probe.item.trace) $"span answers ($id)"
        $traces = ($traces | append $got)
    }
    let answers = ($traces | to json -r | hash sha256)
    let feed = ((visible $records 0 ($end + 1) 0) | get position)
    assert ($applied.slot == $end + 6) "span final policy slot"
    {
        inventory: $facts
        answers: $answers
        history: ($log | to json -r | hash sha256)
        groups: (2 * $pairs)
        start: $start
        through: $end
        feed: $feed
        policy: $applied
        decisions: (decisions $log)
        receipts: (receipts $log)
        traces: $traces
    }
}

def span-outcome [f:closure] {
    try { do $f | ignore; 'accept' } catch {|err| 'reject'}
}

def span-swap [rows:list a:int b:int] {
    $rows | enumerate | each {|r|
        if $r.index == $a {$rows | get $b} else if $r.index == $b {$rows | get $a} else {$r.item}
    }
}

def span-trace-field [probes:list index:int field:string value:any] {
    match $field {
        'through' => ($probes | update $index {|r|$r | upsert trace.through $value})
        'branch' => ($probes | update $index {|r|$r | upsert trace.branch $value})
        'digest' => ($probes | update $index {|r|$r | upsert trace.digest $value})
        _ => (error make {msg: $"unsupported trace field ($field)"})
    }
}

def span-write-field [log:list row:int write:int field:string value:any] {
    $log | update $row {|r|$r | upsert intent.request.action.Update (
        ($r.intent.request.action.Update | update $write {|w|$w | update $field $value}))}
}

def span-drop-write [log:list row:int] {
    $log | update $row {|r|$r | upsert intent.request.action.Update (
        ($r.intent.request.action.Update | take (($r.intent.request.action.Update | length) - 1)))}
}

def span-negative [label:string expected:string f:closure] {
    let got = (span-outcome $f)
    {check: $label expected: $expected got: $got ok: ($got == $expected)}
}

def span-rehearse-cell [data:path cell:string pairs:int expect:record] {
    let dir = ($data | path join 'timed' $cell)
    let trace_doc = (open ($dir | path join 'trace.json'))
    let adjusted = (open ($dir | path join 'history.json'))
    assert ($trace_doc.case.groups == $pairs) "pair count"
    let end = (span-end $pairs)
    let probes = probes $trace_doc.offers
    let made = (logical $adjusted $probes $pairs)
    assert ($made.traces == ($probes | get trace)) "traces differ under span packing"
    assert (($made.feed | length) > 0) "empty parent feed"
    assert ($made.inventory.positions == $expect.positions) "prior position count"
    assert ($made.inventory.retained_bytes == $expect.retained_bytes) "prior retained bytes"
    assert ($made.inventory.mutation_bytes == $expect.mutation_bytes) "prior mutation bytes"

    let p_through = (span-trace-field $probes 0 'through' ((($probes | get 0 | get trace).through) + 4))
    let p_branch = (span-trace-field $probes 0 'branch' 3)
    let p_digest = (span-trace-field $probes 1 'digest' '00')
    let p_id = ($probes | update 1 {|p|$p | update id 0})
    let p_swap = ($probes | update 1 {|p|$p | update trace ($probes | get 0 | get trace)})
    let p_drop = ($probes | take ((2 * $pairs) - 1))
    let p_extra = ($probes | append ($probes | first))

    let l_order = (span-swap $adjusted 24 25)
    let l_cut = ($adjusted | update 31 {|r|$r |
        update intent.request.base.cut.through 28 |
        update intent.request.base.cut.checkpoint 30 |
        update intent.request.base.cut.group 28})
    let l_check = ($adjusted | update 24 {|r|$r | update intent.request.base.cut.checkpoint 25})
    let l_seq = ($adjusted | update 24 {|r|$r | update receipt.sequence 5})
    let l_key = (span-write-field $adjusted 24 0 'key' 99)
    let l_time = (span-write-field $adjusted 25 0 'time' 21)
    let l_count = (span-drop-write $adjusted 24)
    let l_verdict = ($adjusted | update 26 {|r|$r | update verdict 'ReadOnly'})
    let l_policy = ($adjusted | update 30 {|r|$r | update intent.request.base.policy 1})
    let l_tail_branch = ($adjusted | update $end {|r|$r | update intent.request.base.branch 0})
    let l_tail_action = ($adjusted | update ($end + 1) {|r|$r |
        update intent.request.action {Policy: {Deny: [9 false]}}})

    let checks = [
        (span-negative 'baseline' 'accept' {|| logical $adjusted $probes $pairs})
        (span-negative 'first-through' 'reject' {|| logical $adjusted $p_through $pairs})
        (span-negative 'first-branch' 'reject' {|| logical $adjusted $p_branch $pairs})
        (span-negative 'trace-digest' 'reject' {|| logical $adjusted $p_digest $pairs})
        (span-negative 'probe-id' 'reject' {|| logical $adjusted $p_id $pairs})
        (span-negative 'probe-trace-swap' 'reject' {|| logical $adjusted $p_swap $pairs})
        (span-negative 'probe-dropped' 'reject' {|| logical $adjusted $p_drop $pairs})
        (span-negative 'probe-extra' 'reject' {|| logical $adjusted $p_extra $pairs})
        (span-negative 'shared-base' 'reject' {|| logical $l_cut $probes $pairs})
        (span-negative 'base-checkpoint' 'reject' {|| logical $l_check $probes $pairs})
        (span-negative 'history-order' 'reject' {|| logical $l_order $probes $pairs})
        (span-negative 'receipt-sequence' 'reject' {|| logical $l_seq $probes $pairs})
        (span-negative 'action-key' 'reject' {|| logical $l_key $probes $pairs})
        (span-negative 'action-time' 'reject' {|| logical $l_time $probes $pairs})
        (span-negative 'action-count' 'reject' {|| logical $l_count $probes $pairs})
        (span-negative 'verdict' 'reject' {|| logical $l_verdict $probes $pairs})
        (span-negative 'base-policy' 'reject' {|| logical $l_policy $probes $pairs})
        (span-negative 'tail-branch' 'reject' {|| logical $l_tail_branch $probes $pairs})
        (span-negative 'tail-action' 'reject' {|| logical $l_tail_action $probes $pairs})
        (span-negative 'pair-count' 'reject' {|| logical $adjusted $probes ($pairs + 1)})
    ]
    let bad = ($checks | where {|c|not $c.ok})
    {
        cell: $cell
        pairs: $pairs
        probes: (2 * $pairs)
        history: $made.history
        answers: $made.answers
        inventory: $made.inventory
        traces_match: true
        checks: ($checks | length)
        rejected: ($checks | where expected == 'reject' | length)
        accepted: ($checks | where expected == 'accept' | length)
        failures: ($bad | get check)
        ok: (($bad | length) == 0)
    }
}

export def rehearse [data:path] {
    let cells = [
        (span-rehearse-cell $data 'Span-g16-w0-p160000-r0' 16 {positions: 160 retained_bytes: 242117 mutation_bytes: 242130})
        (span-rehearse-cell $data 'Log-g48-w0-p100000-r0' 48 {positions: 416 retained_bytes: 725445 mutation_bytes: 725458})
    ]
    let bad = ($cells | where {|c|not $c.ok})
    {
        schema: 'qoredb-span/rehearse/v1'
        cells: $cells
        negative_checks: ($cells.rejected | math sum)
        ok: (($bad | length) == 0)
    }
}

def main [data?: path, --check] {
    if not $check or $data == null {
        error make {msg: 'usage: nu tools/span-oracle.nu --check DATA'}
    }
    let summary = (rehearse $data)
    print ($summary | to json -r)
    if not $summary.ok {error make {msg: 'span rehearsal rejected a declared case'}}
}
