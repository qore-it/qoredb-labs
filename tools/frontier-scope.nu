#!/usr/bin/env nu
use std assert

def ceil [x:int y:int] {($x // $y) + (if $x mod $y == 0 {0} else {1})}
def guarded [v:int] {ceil (($v + (ceil ($v * 16) 4096)) * 4160) 4096}

# Search the time needed to rotate a single protected population.
def notice [r:record p:record cache:string] {
    let c = $r.card
    let f = $r | get $cache
    let cap = $r.limits
    let known = $f.1
    let placement = $r.scenario.placement
    let n = if $placement == Three {3} else if $placement == Pair4 {4} else {8}
    let divisor = if $n == 3 {1} else if $n == 4 {2} else {5}
    let seconds = $r.scenario.pb * 1000000000000000 // $p.payload_bps
    let read = ceil ((guarded $c.flow.base) * $seconds) 8
    let write = ceil (4 * $p.hot_seconds * $c.full_terms + $n * (ceil (guarded $c.full_terms) $divisor) * ($seconds - $p.hot_seconds)) 8
    let a = $cap.pool - $known.pool
    let queries = $known.pool - $r.bill.pool
    let b = ($cap.source - $r.bill.source) * $r.bill.donors - $r.bill.shared_read - $queries
    let works = {|s|
        let rate = ceil $read $s
        $known.failed == 0 and $rate <= $b and $rate + (ceil $write $s) <= $a
    }
    assert ((do $works $p.shift_seconds) == ($f.3.failed == 0))
    if $known.failed != 0 or $a < 2 or $b < 1 {return null}
    mut low = 0
    mut high = [$read $write] | math max
    while $low + 1 < $high {
        let mid = $low + (($high - $low) // 2)
        if (do $works $mid) {$high = $mid} else {$low = $mid}
    }
    assert (do $works $high)
    assert ($high == 1 or not (do $works ($high - 1)))
    {seconds:$high read:$read write:$write pool_room:$a source_room:$b space:$c.rotating_space}
}

def popcount [s:string] {
    $s | split chars | each {|c|[0 1 1 2 1 2 2 3 1 2 2 3 2 3 3 4] | get ($c | into int -r 16)} | math sum
}

def policy [cases:list] {
    $cases | each {|r|
        let x = $r.result
        let scan = $x.by_design.0
        let choose = $x.by_design.1
        let rule = if $r.family == transfer {popcount $scan} else {
            let mask = 0x555500000000
            let switch = ($scan | into int -r 16) bit-and (0xffffffffffff bit-xor $mask)
            let added = ($choose | into int -r 16) bit-and $mask
            let merged = $switch bit-or $added
            0..47 | where {|i|($merged bit-and (1 bit-shl $i)) != 0} | length
        }
        assert ($rule <= $x.free.1)
        {family:$r.family mode:$r.mode price:$r.bulk_ns pb:$r.pb placement:$r.placement helper:$r.helper
            cached:$r.cached coverage:$r.coverage rule:$rule scan:(popcount $scan) fixed:$x.fixed.1 free:$x.free.1}
    }
}

export def scope [data:path out:path] {
    let plan = open ($data | path join frontier-plan.json)
    let log = open ($data | path join history.json)
    let counts = $log | skip 24 | drop 8 | group-by intent.request.base.branch --to-table | each {|group|
        let words = $group.items.intent.request.action.Update | flatten | get edit.Put |
            each {|text|$text | str lowercase | split row ' ' | uniq} | flatten
        let names = $words | uniq
        {branch:$group.'intent.request.base.branch' postings:($words | length) vocabulary:($names | length)
            literal_bytes:($names | str join | str length --utf-8-bytes)}
    } | sort-by branch
    let sum = $counts | reject branch | math sum
    let priced = $plan | update workload.vocabulary $sum.vocabulary | update workload.literal_bytes $sum.literal_bytes
    assert ($sum.postings == $plan.workload.postings and $priced == (open ($data | path join scoped.json)))
    let cards = open --raw ($data | path join resources.jsonl) | lines
    let second = open --raw ($data | path join scoped.jsonl) | lines
    assert (($cards | length) == 13230 and ($second | length) == 13230)
    let checks = $cards | zip $second | par-each --threads 6 --keep-order {|pair|
        let r = $pair.0 | from json
        let alt = $pair.1 | from json
        assert ($r.design == $alt.design and $r.scenario == $alt.scenario)
        let active = $r.design.indexed in 1..7
        let name = $r.scenario | merge $r.design
        let details = [cold cached] | each {|cache|
            let f = $r | get $cache
            let a = $alt | get $cache
            let moves = if $active {notice $r $plan $cache}
            let changed = $f | zip $a | enumerate | each {|entry|
                let x = $entry.item.0
                let y = $entry.item.1
                assert ($x.min_ppm <= $y.min_ppm)
                if $x.failed == 0 and $y.failed != 0 {$entry.index}
            }
            {cache:$cache changes:$changed move:$moves}
        }
        if ($details | any {|s|not ($s.changes | is-empty) or $s.move != null}) {$name | insert checks $details}
    }
    let moves = $checks | each {|row|$row.checks | each {|test|
        if $test.move != null {$row | reject checks | merge $test.move | insert cache $test.cache}
    }} | flatten
    let changed = $checks | each {|row|$row.checks | each {|test|
        if not ($test.changes | is-empty) {$row | reject checks | merge ($test | reject move)}
    }} | flatten
    let join = open --raw ($data | path join combinations.jsonl) | lines | each {|s|$s | from json}
    let rule = policy $join
    let gaps = $rule | where {|s|$s.free > $s.fixed}
    let penalties = $rule | where {|s|$s.rule < $s.fixed}
    let text = $rule | to tsv
    $text | save --raw ($out | path join rules.tsv)
    let transitions = $moves | to tsv
    $transitions | save --raw ($out | path join notice.tsv)
    let losses = $changed | to json -r
    $losses | save --raw ($out | path join scope-changes.json)
    let known = $gaps | where coverage == 1
    let faster = $known | where {|s|$s.rule == $s.free}
    {scoped:$counts differences:($changed.changes | flatten | length)
        changes_sha256:($losses | hash sha256) rules_sha256:($text | hash sha256)
        notice_sha256:($transitions | hash sha256) switchable:($moves | length)
        first:($moves.seconds | math min) last:($moves.seconds | math max)
        daily:($moves | where seconds <= $plan.shift_seconds | length)
        contexts:($rule | length) free_gain:($gaps | length) known:($known | length)
        rule_closes:($faster | length) regressions:($penalties | length)
        transfer_gain:($gaps | where family == transfer | length)
        shift_gain:($gaps | where coverage == 3 | length)}
}

def main [data:path fresh:path] {
    assert (not ($fresh | path exists))
    mkdir $fresh
    scope $data $fresh | to json -r
}
