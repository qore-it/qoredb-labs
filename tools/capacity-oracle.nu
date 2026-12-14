#!/usr/bin/env nu
# Reconstruct answers from history, not stored result pages.
use std assert
use domain-oracle.nu [effects visible pick results bytes]

const PAGE = 3
const PREFIX = 24
const TAIL = 8
const POINTS = [[key sel]; [0 latest] [0 time] [0 old] [0 '6'] [9 latest] [8 latest]
    [31 latest] [230 latest]]
const QUERIES = [[sel lo hi terms]; [latest 0 48 [red]] [time 0 48 [red]]
    [time 0 48 []] [all 0 2 []]]

def start [case:record] { $PREFIX + 4 * $case.warm }
def cut [case:record] { (start $case) + 4 * $case.groups }
def probe-branch [id:int] { if ($id mod 3) == 2 {1 + ($id mod 2)} else {0} }
def pages [n:int] { [1 ((($n + $PAGE) - 1) // $PAGE)] | math max }

# Parent feed, pre-policy; queries may be on a sibling.
export def answer [records:list id:int through:int] {
    let see = visible $records (probe-branch $id) $through 0
    let by = $see.changes | flatten | group-by key
    let docs = $POINTS | each {|p| pick $by $p.key $p.sel | to json -r }
    let hits = $QUERIES | each {|q| results $by $q.sel $q.lo $q.hi $q.terms }
    let feed = (visible $records 0 $through 0) | where position > ($through - 4)
    let digest = $"[[($docs | str join ',')],($hits | to json -r),($feed | to json -r)]"
    {
        through: $through
        branch: (probe-branch $id)
        pages: ($hits | each {|k| pages ($k | length)})
        hits: ($hits | each {|k| $k | length})
        subscriber_pages: (pages 4)
        positions: ($feed | get position)
        digest: ($digest | hash sha256)
    }
}

def erased [log:list] {
    mut keys = []
    for row in $log {
        let rule = $row.intent.request.action | get -o Policy
        if $rule != null and 'Erase' in ($rule | columns) { $keys = $keys | append ($rule.Erase | into int) }
    }
    $keys
}

export def inventory [log:list records:list] {
    let gone = erased $log
    let docs = $records.changes | flatten
    let sizes = $docs | each {|v| {value: (bytes $v) key: $v.key}}
    let excluded = $sizes | where {|s| $s.key in $gone} | get value | reduce -f 0 {|v a| $a + $v}
    let retained = $sizes | where {|s| $s.key not-in $gone} | get value | reduce -f 0 {|v a| $a + $v}
    {
        deletes: ($docs | where {|v| 'Delete' in ($v.edit | columns)} | length)
        excluded_bytes: $excluded
        mutation_bytes: ($retained + $excluded)
        positions: ($log | length)
        retained_bytes: $retained
        updates: ($records | where {|r| ($r.changes | length) > 0} | length)
        versions: ($docs | length)
    }
}

export def policy [log:list] {
    mut rules = []
    for row in ($log | enumerate) {
        let rule = $row.item.intent.request.action | get -o Policy
        if $rule != null { $rules = $rules | append {position: ($row.index + 1) rule: $rule} }
    }
    let slot = if ($rules | is-empty) {0} else {$rules | last | get position}
    {slot: $slot rules: $rules}
}

export def receipts [log:list] {
    let store = $log | first | get intent.request.base.cut.domain
    for row in $log {
        let r = $row.receipt
        assert ($r.store_id == $store and $r.store_id == $row.intent.request.base.cut.domain) "receipt store changed"
    }
    let rows = $log | each {|r| {store_id: $r.receipt.store_id sequence: $r.receipt.sequence events: $r.receipt.events}}
    {count: ($rows | length) digest: ($rows | to json -r | hash sha256)}
}

# The eight post-horizon positions are the scheduled policy tail of script.rs.
export def tail [log:list end:int] {
    let want = [
        [1 {Update: [{key: 0 time: 1 edit: {Put: 'red private after repair'}}
                {key: 41 time: 0 edit: {Put: 'new voter'}}]}]
        [0 {Policy: {Deny: [9 true]}}]
        [0 {Policy: {Block: [1 true]}}]
        [0 {Policy: {Block: [1 false]}}]
        [0 {Policy: {Deny: [9 false]}}]
        [0 {Policy: {Erase: 31}}]
        [0 {Update: [{key: 0 time: 200 edit: {Put: 'red final tie'}}
                {key: 9 time: 400 edit: {Put: 'blue final'}}]}]
        [2 {Update: [{key: 0 time: 1 edit: {Put: 'green west'}}
                {key: 42 time: 15 edit: {Put: 'red end'}}]}]
    ]
    for row in ($want | enumerate) {
        let x = $log | get ($end + $row.index)
        assert ($x.intent.request.base.branch == $row.item.0) "tail branch"
        assert ($x.intent.request.action == $row.item.1) "tail action"
    }
}

export def decisions [log:list] {
    let rows = $log | enumerate | each {|r| {position: ($r.index + 1) verdict: $r.item.verdict}}
    {count: ($rows | length) digest: ($rows | to json -r | hash sha256)}
}

export def validate [log:list end:int] {
    mut policy = 0
    for item in ($log | enumerate) {
        let req = $item.item.intent.request
        assert ($req.base.policy == $policy)
        if 'Policy' in ($req.action | columns) {$policy = $item.index + 1}
        if $item.index < 24 or $item.index >= $end {continue}
        let k = ($item.index - 24) mod 4
        let g = ($item.index - 24) // 4
        let b = if $k == 3 {1 + $g mod 2} else {0}
        let keys = [$k (9 + $k) (32 + $k * 2) (33 + $k * 2)]
        let effective = if $g mod 3 == 0 {20} else {13 * $g + 5}
        assert ($req.base.branch == $b and $req.action.Update.key == $keys)
        assert ($req.action.Update | all {|w|$w.time == $effective and ($w.edit.Put | str length --utf-8-bytes) == 472})
    }
    assert ($policy == $end + 6)
}

export def logical [log:list offers:list case:record] {
    let start = start $case
    let end = cut $case
    assert (($log | length) == $end + $TAIL) "history length"
    assert (($offers | length) == $case.groups) "offer count"
    validate $log $end
    let records = effects $log --last-mixed $end
    tail $log $end
    let facts = inventory $log $records
    let applied = policy $log
    mut traces = []
    for offer in ($offers | enumerate) {
        let id = $offer.index
        assert ($offer.item.id == $id) "offer order"
        let through = $start + 4 * ($id + 1)
        let got = answer $records $id $through
        assert ($got == $offer.item.trace) $"mixed answers ($id)"
        $traces = $traces | append $got
    }
    let answers = $traces | to json -r | hash sha256
    let feed = (visible $records 0 ($end + 1) 0) | get position
    assert ($applied.slot == $end + 6) "final policy slot"
    {
        inventory: $facts
        answers: $answers
        history: ($log | to json -r | hash sha256)
        groups: $case.groups
        start: $start
        through: $end
        feed: $feed
        policy: $applied
        decisions: (decisions $log)
        receipts: (receipts $log)
        traces: $traces
    }
}
