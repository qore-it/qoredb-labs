#!/usr/bin/env nu
use std assert
use edge-joint.nu scores
use edge-prices.nu edge-query
use select-prices-model.nu popcount

const ALL = 281474976710655
const SHAPES = [Forward Weave Corrections Ties]
const LAYOUTS = [Ticks Marks Order Pruned]
const TESTS = [resident percent cold both extra line gb8 gb32 gb128 gb512 gb2048]

def stage [dir:path name:string] {open --raw ($dir | path join $"($name).out") | from json}
def sha [dir:path name:string] {open --raw ($dir | path join $name) | hash sha256}

def estimate [g:record id:record] {
    let width = if $id.allocation == 512 {4608} else {8192}
    let pages = if $id.online and not $id.churn {$g.prefix_pages} else {$g.pages}
    let denominator = if $id.churn {1} else {576 * $id.runs}
    let writes = 2 * ((900 * ($width + 32) * $pages + $denominator - 1) // $denominator)
    let work = $g.work
    let line = if $g.layout in [Order Pruned] {8 * $work} else {$work}
    let read = ($work * 200000000 + 4095) // 4096
    let cold = (edge-query $width) * $g.cold
    let hot = $read + $writes
    [$hot ($hot + ($cold + 99) // 100) ($hot + $cold) ($hot + $cold) $hot
        ($writes + ($line * 200000000 + 4095) // 4096) $hot $hot $hot $hot $hot]
}

def compare [rows:list geometry:record] {
    let id = $rows.0 | select pb slow allocation replace churn online runs
    let outcomes = $SHAPES | each {|shape|
        let set = $rows | where shape == $shape
        assert (($set.layout | sort) == ($LAYOUTS | sort))
        let choices = $LAYOUTS | enumerate | each {|x|
            let name = $x.item
            let r = $set | where layout == $name | get 0
            let budgets = [8 32 128 512 2048] | each {|gb|
                if $r.directory.resident <= $gb * 1000000000 {$r.masks.0} else {0}
            }
            let masks = $r.masks ++ $budgets
            assert (($masks | length) == 11 and ($masks | all {|m|$m >= 0 and $m <= $ALL}))
            let g = $geometry | get $"($shape)-($name)-($id.runs)"
            {name:$name index:$x.index memory:$r.directory.resident coverage:$masks forecast:(estimate $g $id)}
        }
        let union = 0..10 | each {|j|
            $choices | each {|r|$r.coverage | get $j} | reduce {|v,m|$v | bits or $m}
        }
        let small = $choices | sort-by memory index | get 0
        let causal = 0..10 | each {|i|
            let gb = [0 0 0 0 0 0 8 32 128 512 2048] | get $i
            let permitted = $choices | where {|c|$gb == 0 or $c.memory <= 1000000000 * $gb}
            if ($permitted | is-empty) {
                {layout:'blocked' coverage:0}
            } else {
                let chosen = $permitted | each {|p|$p | insert score ($p.forecast | get $i)} |
                    sort-by score memory index | get 0
                {layout:$chosen.name coverage:($chosen.coverage | get $i)}
            }
        }
        {shape:$shape smallest:$small.name causal:$causal.layout masks:($choices.coverage ++ [$small.coverage $causal.coverage $union])}
    }
    let counts = ($LAYOUTS ++ [smallest causal oracle]) | enumerate | each {|p|
        let mask = 0..10 | each {|j|
            $outcomes | each {|s|popcount ($s.masks | get $p.index | get $j)} | math sum
        }
        {policy:$p.item counts:$mask}
    } | transpose -ird
    let fixed = 0..10 | each {|j|$LAYOUTS | each {|l|$counts | get $l | get $j} | math max}
    let headroom = 0..10 | each {|j|
        let option = $counts.oracle | get $j
        let smaller = $counts.smallest | get $j
        let predicted = $counts.causal | get $j
        let best = $fixed | get $j
        assert ($option >= $smaller and $option >= $best and $option >= $predicted)
        {static:($option - $best) small:($option - $smaller) causal:($option - $predicted)
            beyond:($option - ([$best $smaller $predicted] | math max))}
    }
    $id | merge {fixed:$fixed counts:$counts headroom:$headroom outcomes:$outcomes}
}

export def joint [d:path] {
    let profile = open docs/research/weave-plan.json
    let bound = open ($d | path join select.json)
    assert ($profile.select_sha256 == (sha $d select.json) and $profile.schedule_sha256 == (sha $d schedule.out))
    let schedule = stage $d schedule
    assert ($schedule.probe_sha256 == (sha $d chronology.json))
    assert ($schedule.variants.6.shape == Shift and $schedule.variants.9.shape == Fresh)
    assert ($schedule.flights_ns == [0 250 1000 5000] and $schedule.modes == [Pipeline Mixed Turn])
    assert (($schedule.rows | length) == 112)
    for e in ($schedule.rows | enumerate) {
        let n = $e.index
        let ix = if $n < 48 {$n} else {$n - 48}
        assert ($e.item.case == $n and $e.item.id == 4 * $ix + 2 and $e.item.transfer == ($n >= 48))
    }
    let price = stage $d price
    let geometry = (stage $d depth).rows | each {|g|
        {name:$"($g.shape)-($g.layout)-($g.runs)" g:$g}
    } | transpose -ird
    assert ((sha $d diagnostic.sha256) == 'afeef2b7b48bfeb4101e0071d8c3dfdc4a1a8d821d7d361c74d32ebeb99c4951')
    assert ($price.schema == 'qoredb-weave/price/v1' and $price.depth_sha256 == (sha $d depth.out))
    let groups = $price.rows | group-by {|r|$r | select pb slow allocation replace churn online runs | to nuon} --to-table
    assert (($groups | length) == 512)
    let decisions = $groups | par-each --threads 8 --keep-order {|g| compare $g.items $geometry }
    let masks = $decisions.outcomes | flatten | each {|s|$s.masks | flatten} | flatten | uniq | sort
    let matched = $masks | par-each --threads 6 --keep-order {|m|scores $schedule false 6 $m}
    assert ($matched.mask == $masks)
    let prior = $bound.reports.policies
    for item in $matched {
        let old = $prior.matched | where mask == $item.mask
        if not ($old | is-empty) {assert ($old.0 == $item)}
    }
    let epochs = $prior.epochs | par-each --threads 4 --keep-order {|e|
        let transfer = $e.name | str starts-with 'transfer'
        let index = if ($e.name | str ends-with 'Fresh') {9} else {6}
        assert ($e.timeline == (scores $schedule $transfer $index (if not $transfer {$ALL})))
        $e
    }
    assert (($epochs | length) == 4)
    let scenarios = $TESTS | enumerate | each {|t|
        let benefit = $decisions | each {|r|$r.headroom | get $t.index}
        {scenario:$t.item groups:($benefit | length) above_fixed:($benefit | where static > 0 | length)
            above_smallest:($benefit | where small > 0 | length) above_causal:($benefit | where causal > 0 | length)
            beyond_controls:($benefit | where beyond > 0 | length)
            max_beyond:($benefit.beyond | math max) gained:($benefit.beyond | math sum)}
    }
    {schema:'qoredb-weave/joint/v1' qualification_evidence:false price_sha256:(sha $d price.out)
        schedule_sha256:$profile.schedule_sha256 layouts:$LAYOUTS shapes:$SHAPES scenarios:$scenarios
        epochs:$epochs matched:$matched decisions:$decisions}
}

def main [data:path] {joint $data | to json -r}
