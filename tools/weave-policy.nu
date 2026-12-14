use std assert
use select-prices-model.nu popcount

def stage [d:path n:string] {open --raw ($d | path join $"($n).out") | from json}
def key [r:record] {[$r.pb $r.slow $r.allocation $r.replace $r.churn $r.online $r.runs] | to nuon}

def choice [rows:list g:record] {
    let lookup = [0 0 0 0 0 0 8 32 128 512 2048]
    let estimates = $rows | enumerate | each {|i|
        let r = $i.item
        let k = $g | get $"($r.layout)/($r.shape)/($r.runs)"
        let bytes = if $r.allocation == 512 {4608} else {8192}
        let index = if $r.online and not $r.churn {$k.prefix_pages} else {$k.pages}
        let divisor = if $r.churn {1} else {576 * $k.runs}
        let outgoing = 2 * (((32 + $bytes) * $index * 900 - 1) // $divisor + 1)
        let missed = ((200000000 * (64 + 9 * $bytes) + 16383) // 16384) * $k.cold
        let costs = 0..10 | each {|j|
            let mult = if $j == 5 and $r.layout in [Pruned Order] {8} else {1}
            let demand = (200000000 * $k.work * $mult + 4095) // 4096
            let extra = if $j == 1 {($missed + 99) // 100} else if $j in [2 3] {$missed} else {0}
            let gb = $lookup | get $j
            if $gb > 0 and $r.directory.resident > $gb * 1000000000 {null} else {$outgoing + $demand + $extra}
        } --keep-empty
        {name:$r.layout order:$i.index costs:$costs size:$r.directory.resident}
    }
    0..10 | each {|j|
        let candidates = $estimates | each {|q|
            let cost = $q.costs | get $j
            if $cost != null {$q | insert demand $cost}
        }
        if ($candidates | is-empty) {'blocked'} else {$candidates | sort-by demand size order | get 0.name}
    }
}

def compare [q:record prices:list g:record] {
    let names = [Ticks Marks Order Pruned]
    assert ($q.outcomes.shape == [Forward Weave Corrections Ties])
    for path in $q.outcomes {
        let rows = $names | each {|l|$prices | where layout == $l and shape == $path.shape | get 0}
        let cheap = $rows | sort-by directory.resident | get 0.layout
        let chosen = choice $rows $g
        assert ($path.smallest == $cheap and $path.causal == $chosen)
        let table = $rows | each {|r|
            let mem = [8 32 128 512 2048] | each {|gb|
                if $gb * 1000000000 < $r.directory.resident {0} else {$r.masks.0}
            }
            {name:$r.layout mask:($r.masks ++ $mem)}
        }
        assert ($table.mask == ($path.masks | slice 0..3))
        let masks = $table | transpose -ird
        assert (($masks | get $cheap) == $path.masks.4)
        for j in 0..10 {
            let pick = $chosen | get $j
            let expected = if $pick == blocked {0} else {$masks | get $pick | get $j}
            assert ($expected == ($path.masks.5 | get $j))
            let union = $table | each {|t|$t.mask | get $j} | reduce --fold 0 {|n,u|$u | bits or $n}
            assert ($union == ($path.masks.6 | get $j))
        }
    }
    let policies = ($names ++ [smallest causal oracle]) | enumerate
    for j in 0..10 {
        let counts = $policies | each {|p|
            let c = $q.outcomes | each {|o|popcount ($o.masks | get $p.index | get $j)} | math sum
            assert ($c == ($q.counts | get $p.item | get $j))
            $c
        }
        let best = $counts | slice 0..3 | math max
        let baseline = [$best $counts.4 $counts.5] | math max
        let free = $counts.6
        assert ($best == ($q.fixed | get $j))
        assert (($q.headroom | get $j) == {static:($free - $best) small:($free - $counts.4)
            causal:($free - $counts.5) beyond:($free - $baseline)})
    }
    key $q
}

def timing [m:record schedule:record] {
    let covered = $schedule.rows | enumerate | where {|r|
        $r.index < 48 and (($m.mask | bits shr $r.index) mod 2 == 1)
    } | each {|r|$r.item.variants.6}
    assert (($covered | length) == $m.calendars)
    for f in 0..3 {
        let result = $m.counts | get $f
        assert ($result.flight == ($schedule.flights_ns | get $f))
        let test = $schedule.variants.6.ns | enumerate | each {|p|
            let cost = $p.item + $result.flight
            let amounts = 0..2 | each {|mode|$covered | where {|v|($v.limit | get $mode) >= $cost} | length}
            let fill = $covered | where {|v|(($v.fill | get $f) | bits and (1 | bits shl $p.index)) != 0} | length
            {amount:($amounts | append $fill)}
        }
        assert ($result.model == $test.0.amount)
        for k in 0..3 {
            let timed = $test | skip 1 | each {|r|$r.amount | get $k}
            assert (($timed | math sum) == ($result.timed | get $k))
            assert (($timed | where $it == $m.calendars | length) == ($result.all_available | get $k))
        }
    }
    $m
}

export def decisions [dir:path] {
    let j = stage $dir joint
    assert ($j.price_sha256 == (open --raw ($dir | path join price.out) | hash sha256))
    let prices = (stage $dir price).rows | group-by {|r|key $r}
    let depth = (stage $dir depth).rows | each {|r|{name:$"($r.layout)/($r.shape)/($r.runs)" g:$r}} | transpose -ird
    let checked = $j.decisions | par-each --threads 8 {|q|compare $q ($prices | get (key $q)) $depth}
    assert (($checked | uniq | length) == 512)
    let schedule = stage $dir schedule
    let matched = $j.matched | par-each --keep-order --threads 8 {|m|timing $m $schedule}
    let masks = $j.decisions.outcomes | flatten | get masks | flatten | flatten | uniq | sort
    assert ($masks == $matched.mask and ($j.scenarios | length) == 11)
    let focus = $j.decisions | where pb == 2 and slow == 25 and allocation == 512 and replace and not churn |
        each {|q|{runs:$q.runs online:$q.online best:$q.fixed small:$q.counts.smallest predicted:$q.counts.causal free:$q.counts.oracle}}
    let residual = $j.decisions | each {|q|
        $q.headroom | enumerate | where item.beyond > 0 | each {|w|
            $q | select pb slow allocation replace churn online runs |
                merge {scenario:($j.scenarios | get $w.index | get scenario) extra:$w.item.beyond}
        }
    } | flatten
    assert (($residual | length) == ($j.scenarios.beyond_controls | math sum))
    let envelope = $j.decisions.outcomes | flatten | each {|s|
        let matches = 0..10 | each {|i|
            let best = $s.masks.6 | get $i
            [0 1 2 3] | any {|l|($s.masks | get $l | get $i) == $best}
        }
        {total:($matches | length) achieved:($matches | where $it | length)}
    }
    {ok:true groups:($checked | length) scenarios:$j.scenarios focus:$focus epochs:$j.epochs
        matched:$matched gains:($residual | length) witnesses:$residual
        one_layout:($envelope.achieved | math sum) contexts:($envelope.total | math sum)}
}
