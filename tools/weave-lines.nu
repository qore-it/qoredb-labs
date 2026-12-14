use std assert
use weave-bind.nu [sha stage]

export def history [v:record] {
    let branch = $v.path mod 4
    let key = $v.path // 4
    let n = 9 * ($v.runs + (if $branch == 0 {0} else {1}))
    1..$n | each {|p|
        let b = if $p <= 9 {0} else {$branch}
        let i = ($p - 1) // 9
        let t = match $v.shape {
            Forward => {3 * $p}
            Weave => {256 * (($p - 1) mod 9) + $i}
            Ties => {5 * (($p + 2 * $key + $b) mod 5)}
            Corrections => {
                if $key == 0 and $p <= 18 {500 + $p} else if $key == 0 and $p == 19 {2 + $b} else {
                    (149 * $p + 53 * $key + 29 * $b) mod 997
                }
            }
        }
        {t:($t * 1000003) p:$p band:$i}
    }
}

def projection [points:list] {
    # The two neighbors of an insertion are known on reverse deletion.
    let sorted = $points | sort-by t p
    mut active = $sorted.p
    mut events = []
    for point in ($points | reverse) {
        let k = $active | enumerate | where item == $point.p | get 0.index
        let changed = $k == 0 or (($active | get ($k - 1)) - 1) // 9 != $point.band
        if $changed {
            let next = if $k + 1 < ($active | length) {
                let successor = $points | get (($active | get ($k + 1)) - 1)
                let tied = $points | where t == $successor.t and p < $point.p
                $tied | get (($tied | length) - 1)
            }
            $events = $events | append {at:$point next:$next}
        }
        $active = $active | drop nth $k
    }
    mut kept = []
    for event in ($events | reverse) {
        $kept = $kept | append $event.at
        if $event.next != null and $event.at.band != $event.next.band and $event.next.t not-in $kept.t {
            $kept = $kept | append $event.next
        }
    }
    $kept | sort-by t p
}

def walk [nodes:list cut:int time:int free:int] {
    mut visit = []
    mut pending = [{a:0 b:($nodes | length) level:0}]
    while not ($pending | is-empty) {
        let span = $pending.0
        $pending = $pending | skip 1
        if $span.a == $span.b {continue}
        let mid = ($span.a + $span.b) // 2
        if $span.level >= $free {$visit = $visit | append $mid}
        let subset = $nodes | slice $span.a..<$span.b
        if ($subset.p | math min) > $cut {continue}
        let center = $nodes | get $mid
        let depth = $span.level + 1
        if $center.t <= $time {
            let right = $nodes | slice ($mid + 1)..<$span.b
            let possible = $right | any {|n|$n.t <= $time and $n.p <= $cut}
            if not ($possible or $center.p <= $cut) {
                $pending = $pending | prepend {a:$span.a b:$mid level:$depth}
            }
            $pending = $pending | prepend {a:($mid + 1) b:$span.b level:$depth}
        } else {
            $pending = $pending | prepend {a:$span.a b:$mid level:$depth}
        }
    }
    $visit | sort
}

def check [v:record r:record g:record] {
    let points = history $v
    let nodes = if $v.layout == Order {$points | sort-by t p} else {projection $points}
    assert (($nodes | length) * 8 == ($g.sizes | get $v.path))
    assert ($v.path == $g.witness.bytes.0)
    let offset = if $v.path == 0 {0} else {$g.sizes | slice 0..<$v.path | math sum}
    assert ($offset == $v.offset)
    let spare = 8000000000 - $r.case190.read - $r.case190.write
    let source = 2560000000 - $r.case190.source
    let max = ($r.directory.query_memory + ([$spare $source] | math min)) * 4096 // 200000000
    let allowance = $max - $r.directory.lookup + $g.work
    assert ($spare == $v.shared and $source == $v.source and $allowance == $v.query_bytes)
    assert ($v.allowed == $allowance // 64 and $v.tests.free == [0 1 2 3])
    assert ($v.probes == ((($points.t | uniq | length) + 1) * (($points | length) + 1)))
    for test in $v.tests {
        for probe in ($test.pair | append $test.contiguous) {
            let bound = $probe.request.1
            let cut = $probe.request.0
            assert ($bound == -1 or $bound in $points.t)
            assert ($cut >= 0 and $cut <= ($points | length))
            let seen = walk $nodes $cut $bound $test.free
            assert ($seen == $probe.nodes) $"trace ($v.shape) ($v.runs) ($v.path) ($test.free)"
        }
        let lines = $test.contiguous.nodes | each {|i|($offset + $i * 8) // 64} | uniq | length
        let a = $test.pair.0.nodes
        let b = $test.pair.1.nodes
        let intersection = $a | where {|i|$i in $b} | length
        let union = $a | append $b | uniq | length
        let slots = (($intersection + 7) // 8) + (($union + 7) // 8)
        let bound = ($slots + 1) // 2
        assert ($lines == $test.actual and $test.floor == $bound and $test.shared == $intersection)
        assert ($test.refuted == ($bound > $v.allowed) and $test.floor <= $lines)
    }
    {shape:$v.shape layout:$v.layout runs:$v.runs path:$v.path cap:$v.allowed
        logical:$g.work single:$v.tests.0.single pair:$v.tests.0.floor actual:$v.tests.0.actual}
}

def id [v:record] {$"($v.shape)/($v.layout)/($v.runs)"}

export def certificates [data:path] {
    let lines = stage $data lines
    assert ($lines.schema == 'qoredb-weave/lines/v1' and not $lines.qualification_evidence)
    assert ($lines.price_sha256 == (sha $data price.out) and $lines.joint_sha256 == (sha $data joint.out))
    assert ($lines.diagnostic_sha256 == (sha $data lines.md))
    let prices = (stage $data price).rows | where pb == 2 and slow == 25 and allocation == 512 and replace and not churn and online |
        each {|r|{k:(id $r) value:$r}} | transpose -ird
    let shapes = (stage $data depth).rows | where layout in [Order Pruned] and runs in [2 8 32 64 128] |
        each {|r|{k:(id $r) value:$r}} | transpose -ird
    assert (($lines.rows | each {|row|id $row} | uniq | length) == 40)
    let cases = $lines.rows | par-each --threads 8 --keep-order {|row|
        let key = id $row
        check $row ($prices | get $key) ($shapes | get $key)
    }
    assert (($cases | length) == 40)
    let totals = 0..3 | each {|i|
        {levels:$i
            single:($lines.rows | where {|v|($v.tests | get $i).single > $v.allowed} | length)
            bound:($lines.rows | where {|v|($v.tests | get $i).refuted} | length)
            contiguous:($lines.rows | where {|v|($v.tests | get $i).actual > $v.allowed} | length)}
    }
    {ok:true probes:($lines.rows.probes | math sum) witnesses:(40 * 4 * 3) totals:$totals cases:$cases}
}
