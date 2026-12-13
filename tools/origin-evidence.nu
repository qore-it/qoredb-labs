#!/usr/bin/env nu
use std assert
use origin-check.nu verify-data

const plan = "docs/research/origin-plan.json"
const stages = [release-space recovery histories online price]

def request [i] {
    let writes = match $i {
        1 => [{key:1 time:30 value:1} {key:129 time:30 value:2}]
        2 => [{key:10 time:2 value:2}]
        3 => [{key:11 time:3 value:3}]
        4 | 48 => []
        5 => [{key:1 time:30 value:5}]
        6 => [{key:1 time:5 value:6}]
        7 => [{key:7 time:1 value:7}]
        _ => [{key:(20 + $i mod 7) time:$i value:$i}]
    }
    let empty = match $i {2 | 3 => [10 12], 4 => [5 6], _ => null}
    {actor:0 at:0 id:(100 + $i) empty:$empty puts:$writes erase:(if $i == 48 {7} else {null})}
}

def history [x] {
    let requests = (1..48 | each {|i| request $i})
    assert ($x.requests == $requests and $x.cuts == 49)
    let receipts = (1..48 | each {|i|
        let verdict = match $i {3 => "Conflict", 4 => "ReadOnly", _ => "Commit"}
        let events = if $verdict == Commit {($requests | get ($i - 1) | get puts | length)} else {0}
        {id:(100 + $i) position:$i events:$events verdict:$verdict}
    })
    assert ($receipts == $x.receipts)
    let feed = ($receipts | where events > 0 | each {|r|
        let items = ($requests | get ($r.position - 1) | get puts | each {|p|
            if $p.key == 7 {"Erased"} else {{Value:$p}}
        })
        {id:$r.id position:$r.position events:$items}
    })
    assert ($feed == $x.feed)
    let c = $x.controls
    assert ($c.aborted == $receipts.2 and $c.erasure == $feed.4)
    assert ($c.parent_tip == 48 and $c.lost_reply_retries == 48 and $c.fork == 2)
    assert ($c.private == [{position:50 id:900 events:[{Value:{key:1 time:31 value:900}}]}])
    assert ($c.late == $requests.5 and $c.tie == $requests.4)
    assert ($c.discarded_tail == [$feed.6] and $c.new_tail == [{position:9 id:109 events:[{Value:{key:1 time:88 value:777}}]}])
    let d = $x.distinctions
    assert ($d.orders == [[0 1] [1 0]] and $d.merge_matches == [true false])
    assert ($d.streams.0 == [[0] [1]] and $d.streams.0 == $d.streams.1)
    assert ($d.hole.0.0 == 0 and $d.hole.1.0 == 15 and $d.hole.0.1 == $d.hole.1.1)
    assert (($d.hole.0.1 | length) == 14 and ($d.hole.0.1 | all {|b| $b}))
    assert ($d.choices.0.0 == [10 12] and $d.choices.1.0 == [10 12])
    assert (($d.choices | each {|pair| $pair.1.0.events.0.Value.value}) == [31 32])
}

def mask-size [bits] {
    mut x = $bits
    mut count = 0
    while $x > 0 {
        $x = ($x bit-and ($x - 1))
        $count += 1
    }
    $count
}

def views [l] {
    let full = ($l.release | length) - 1
    let covers = (0..$full | where {|m| $l.losses | any {|x| ($x bit-and $m) == $m}})
    let ids = ($covers | each {|m|
        0..$full | where {|s| ($m bit-and $s) == 0} | each {|s|
            let lo = ($l.release | get $s)
            let hi = ($l.release | get ($s bit-or $m))
            assert (($hi - $lo) in [0 8])
            ($hi // 8) + (if $lo == $hi {0} else {7})
        }
    } | flatten)
    let hist = (0..6 | each {|j| $ids | where {|k| ($k mod 7) == $j} | length})
    let first = ($ids | where {|k| $k < 7} | length)
    let n = ($ids | length)
    let replay = $hist.0 + $hist.1
    {
        covers:$covers
        expected:{name:$l.name intervals:$n installed:$hist by_debt:[$first ($n - $first)]
            input_replayed:$replay input_refused:($n - $replay) beyond_eight:($n - $replay)}
    }
}

def recovery [l covers r] {
    let size = ($l.release | length)
    let n = ($covers | length)
    let pc = (0..<($size) | each {|s| mask-size $s})
    let classes = ($covers | each {|m|
        let eligible = $l.marks - ($pc | get $m)
        let choices = (1 bit-shl $eligible)
        let picked = ($pc | slice 0..<($choices) | where {|k| $k >= $l.quorum} | length)
        let hidden = ($covers | each {|lost|
            let free = ($lost bit-and (($size - 1) bit-xor $m))
            (1 bit-shl ($pc | get $free)) - 1
        } | math sum)
        {total:$choices chosen:$picked hidden:$hidden linked:(2 * $size - (1 bit-shl ($pc | get $m)))}
    })
    let common = {
        worlds:($size * $n * $n) ballots:($size * $n * ($classes | get total | math sum))
        chosen:($size * $n * ($classes | get chosen | math sum))
        missed_nonempty:($size * ($classes | get hidden | math sum)) worst_with_proof:8
    }
    assert ($r.name == $l.name)
    for field in [full degraded_width] {
        let width = if $field == full {$l.healthy} else {$l.guaranteed}
        let sweep = ($r | get $field)
        assert (($sweep | reject worst_without_proof first_excess) == $common)
        assert ($sweep.worst_without_proof == ([$width 16] | math min))
        let e = $sweep.first_excess
        if $width <= 8 {
            assert ($e == null)
        } else {
            for v in [$e.first $e.second] {
                assert ($v.missing in $covers and ($v.visible bit-and $v.missing) == 0)
            }
            let hidden = ($e.first.missing bit-or $e.second.missing)
            let difference = ($e.first.visible bit-xor $e.second.visible)
            assert (($hidden bit-and $difference) == $difference)
            let value = {|s| [($l.release | get $s) $width] | math min}
            assert ($e.earlier_floor == (do $value $e.first.visible) and $e.local_floor == (do $value $e.second.visible))
            assert ($e.adopted == (do $value ($e.first.visible bit-or $e.first.missing)))
            assert ($e.adopted - $e.local_floor > 8 and $e.adopted - $e.earlier_floor <= 8)
        }
    }
    let b = $r.boundary
    assert ($b.missing == $l.chain.0 and $b.solitary == $l.guaranteed and $b.chosen == $l.healthy)
    assert ($b.linked_gap == 8 and $b.unbound_gap == 2 * $l.healthy - $l.guaranteed)
    assert ($b.linked_observations == ($classes | get linked | math sum))
    assert ($b.refusals == [
        other-manifest delayed-mark lone-accept unapplied absent-root foreign-parent old-recovery
        reused-promises missing-cover duplicate-witness different-cut different-epoch
    ])
}

def depth [d] {
    assert (($d.levels | length) == 6 and ($d.tight | length) == 8)
    assert (($d.levels | get orders) == [1 2 7 40 357 4824])
    for row in ($d.levels | enumerate) {
        let n = $row.index + 1
        let level = $row.item
        assert ($level.events == $n and $level.assignments == $level.orders * ((1 bit-shl $n) - 2))
        assert (($level.counts | length) == $n + 1 and ($level.counts | flatten | math sum) == $level.assignments)
        for i in 0..$n {
            let counts = ($level.counts | get $i)
            assert (($counts | length) == $n + 1)
            for j in 0..$n {
                let count = ($counts | get $j)
                assert (($count | describe) == int and $count >= 0)
                if $count != 0 {assert ($j > 0 and ($j == $i or $j + 1 == $i))}
            }
        }
        assert ((0..$n | each {|i| $level.counts | get $i | get $i} | math sum) == $level.tight)
    }
    assert (($d.levels | get ideals) == [0 14 240 4998 144720 5978536])
    for v in ($d.tight | enumerate) {
        let k = $v.index + 1
        let t = $v.item
        let size = (1 bit-shl (2 * $k))
        assert ($t.depth == $k and $t.ideals == 3 * $k + 1 and $t.a == ($size - 1) // 3)
        assert ($t.parents == (0..<(2 * $k) | each {|i| (1 bit-shl (2 * ($i // 2))) - 1}))
        assert (($t.path | length) == $k + 1 and $t.path.0 == $size - 1)
        let b = (($size - 1) bit-xor $t.a)
        for cut in $t.path {
            assert ($cut >= 0 and $cut < $size)
            for i in 0..<(2 * $k) {
                let pre = ($t.parents | get $i)
                if ($cut bit-and (1 bit-shl $i)) > 0 {assert (($cut bit-and $pre) == $pre)}
            }
        }
        for pair in ($t.path | window 2) {
            let changed = ($pair.0 bit-xor $pair.1)
            assert (($changed bit-and $b) == 0 or ($changed bit-and $t.a) == 0)
        }
        let terminal = ($t.path | last)
        assert (($terminal bit-and $t.a) == 0 or ($terminal bit-and $b) == 0)
    }
    assert ($d.parallel == {events:16 depth:1 ideals:65536 path:[65535 255]})
}

def near [x y] {assert (($x - $y | math abs) <= 0.000001)}

def cost [table price] {
    let old = (open docs/research/closure-014.json)
    assert ($price.previous == {sha256:$old.evidence_sha256 vote_total_us:88327 groups:16 whole_us:5521})
    assert (($price.rows | length) == 16 and ($price.oracle | length) == 8)
    for item in ($price.rows | enumerate) {
        let i = $item.index mod 8
        let layout = ($table.layouts | get $i)
        let r = $item.item
        let u = if $item.index < 8 {1000} else {500}
        let w = $layout.guaranteed
        let marks = $layout.marks
        let limit = $u * $w / 125
        assert ($r.name == $layout.name and $r.useful == $u and $r.max_cycle_us == $limit)
        assert ($r.extra_us == $limit - 200 and $r.ready_wave_bytes == 3 * $w * ($u + 72))
        near $r.witness_marks_s ($marks * 1e8 / ($u * $w))
        near $r.witness_bytes_s (64 * $r.witness_marks_s)
        near $r.ready_bytes_s (3e8 * (1 + 72 / $u))
        if $limit > 200 {near $r.serial_prep_min_gbs ($r.ready_wave_bytes / (1000 * ($limit - 200)))} else {
            assert ($r.serial_prep_min_gbs == null)
        }
        let expected = ([32 64 128 200 256 500 5521] | each {|us|
            let need = (($us * 125 + $u - 1) // $u)
            {
                us:$us need:$need before_loss:($need <= $layout.healthy)
                after_loss:($us <= $limit) count_only:($need <= $layout.count_guaranteed)
                twice:($us <= $limit / 2) no_prebuilt:($need <= 8 and $us <= $limit)
            }
        })
        assert ($r.intervals == $expected)
        let opt = ($price.oracle | get $i)
        assert ($opt == {name:$r.name over_count:($w - $layout.count_guaranteed) over_exact:0})
        assert (($r.scale | get pb) == [2 10])
        for s in $r.scale {
            let count = $s.pb * 1_000_000_000_000_000 // $u
            assert ($s.history_bytes == $count * ($u + 72))
            assert ($s.witness_bytes == 64 * $marks * (1 + (($count - 1) // $w)))
            assert ($s.physical_bytes == 4 * $s.history_bytes + $s.witness_bytes)
            near $s.audit_gbs ($s.physical_bytes / 2.592e15)
            near $s.read_gbs ($s.audit_gbs + $s.history_bytes / 8.64e16 + 0.7 + 0.4 * (1 + 72 / $u))
            assert ($s.fixed_fit == ($s.read_gbs <= 8) and $s.elastic_fit == ($s.read_gbs <= 4 * $s.pb))
        }
    }
}

def main [data:path output:path --recorded] {
    assert (not ($output | path exists)) "use a fresh evidence file"
    let raw = (open --raw $plan)
    let plan_hash = ($raw | hash sha256)
    let protocol = (open --raw docs/research/origin-protocol.md)
    assert ($protocol | str contains $plan_hash)
    let extension = (open --raw docs/research/origin-depth-protocol.md)
    assert ($extension | str contains ($protocol | hash sha256))
    let parts = ($stages | each {|k|
        let text = (open --raw ($data | path join $"($k).out"))
        let value = ($text | from json)
        assert ($value.qualification_evidence == false)
        if $k != online {assert ($value.plan_sha256 == $plan_hash)}
        {key:$k sha:($text | hash sha256) value:$value}
    })
    let tab = $parts.0.value
    let report = (open --raw ($data | path join release-space.out))
    let checked = (verify-data ($raw | from json) $raw $tab $report)
    assert ($extension | str contains $parts.0.sha)
    let rec = $parts.1.value
    let hist = $parts.2.value
    let graph = $parts.3.value
    let prices = $parts.4.value
    for pair in [[recovery $rec] [histories $hist] [depth $graph] [planning $prices]] {
        assert ($pair.1.schema == $"qoredb-origin/($pair.0)/v1")
    }
    assert ($hist.report_sha256 == $checked.report_sha256)
    assert (($hist.layouts | length) == 8 and ($rec.layouts | length) == 8)
    history $hist
    depth $graph
    cost $tab $prices
    for entry in ($tab.layouts | enumerate) {
        let masks = (views $entry.item)
        assert ($masks.expected == ($hist.layouts | get $entry.index)) $"bad intervals for ($entry.item.name)"
        recovery $entry.item $masks.covers ($rec.layouts | get $entry.index)
    }
    let packet = ({
        schema:"qoredb-origin/study/v1" qualification_evidence:false
        protocol_sha256:($protocol | hash sha256) extension_sha256:($extension | hash sha256)
        plan:($raw | from json) checked:$checked stages:$parts
    } | to json -r)
    let sha = ($packet | hash sha256)
    if $recorded {
        let note = (open docs/research/origin-015.json)
        assert ($note.change.plan_sha256 == ($protocol|hash sha256))
        assert ($note.evidence_sha256 == $sha) "changed recorded packet"
    }
    $packet | save --raw $output
    print ({
        packet:$sha layouts:($tab.layouts | length) passing:$checked.passing
        masks:($tab.layouts | each {|l| $l.release | length} | math sum)
        intervals:($hist.layouts | get intervals | math sum) need_replay:($hist.layouts | get input_refused | math sum)
        elections:($rec.layouts | get full.worlds | math sum)
        assignments:($graph.levels | get assignments | math sum) ideals:($graph.levels | get ideals | math sum)
    } | to json -r)
}
