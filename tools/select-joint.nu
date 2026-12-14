#!/usr/bin/env nu
use std assert
use edge-joint.nu scores

const ALL = 281474976710655
const SHAPES = [Clock Shuffle Reverse Corrections Ties Gaps]
const STAGES = [resident 1% 5% 10% 25% 100% cold_route cold_both second_band replay
    gb8 gb32 gb128 gb512 gb2048 worst8 worst32 worst128 worst512 worst2048]

def raw [d:path name:string] {open --raw ($d | path join $"($name).out")}
def pop [m:int] {$m | format bits | str replace -ar '[^1]' '' | str length}

def placements [cases:list width:int] {
    let groups = $cases | group-by shape
    let layouts = if $width == 0 {[Flat Log Switch]} else {[Ticks Steps]}
    assert (($groups | columns | sort) == ($SHAPES | sort))
    let by_shape = $SHAPES | each {|shape|
        let r = $groups | get $shape
        let expected = if $width == 0 and $shape == Clock { $layouts | append Formula } else {$layouts}
        assert (($r.layout | sort) == ($expected | sort))
        let choices = $r | each {|q|
            let masks = $q.fixed | append $q.extra | append $q.cache | append $q.adversarial
            assert (($masks | length) == 20 and ($masks | all {|m|$m >= 0 and $m <= $ALL}))
            {name:$q.layout masks:$masks}
        } | transpose -ird
        let policy = if $width == 0 {
            assert ($choices.Log == $choices.Switch)
            if $shape == Clock {'Formula'} else {'Switch'}
        } else {
            $r | sort-by directory.full_resident | get 0.layout
        }
        let static = $layouts | each {|l|{m:($choices | get $l)}} | get m
        let oracle = 0..19 | each {|i|
            $expected | each {|l|$choices | get $l | get $i} | reduce {|a,b|$a | bits or $b}
        }
        {shape:$shape choice:$policy masks:($static | append [($choices | get $policy) $oracle])}
    }
    let columns = $layouts | append [causal free]
    let masks = $columns | enumerate | each {|i|
        let per_shape = $by_shape | each {|r|{m:($r.masks | get $i.index)}} | get m
        let n = 0..19 | each {|s|$per_shape | each {|m|pop ($m | get $s)} | math sum}
        {name:$i.item counts:$n}
    } | transpose -ird
    let fixed = 0..19 | each {|s|$layouts | each {|l|$masks | get $l | get $s} | math max}
    let improvements = 0..19 | each {|s|
        let bound = $masks.free | get $s
        let simple = $masks.causal | get $s
        let best = $fixed | get $s
        assert ($bound >= $simple and $bound >= $best)
        {oracle:($bound - $best) causal:($simple - $best) unexplained:($bound - ([$best $simple] | math max))}
    }
    {width:$width counts:$masks fixed:$fixed gains:$improvements policies:$columns cases:$by_shape}
}

def main [data:path] {
    let spec = open docs/research/select-plan.json
    let edge = open ($data | path join edge.json)
    let schedule = raw $data schedule | from json
    assert (((raw $data schedule | hash sha256) == $spec.schedule_sha256) and
        ((open --raw ($data | path join edge.json) | hash sha256) == $spec.edge_sha256))
    assert ($schedule.probe_sha256 == (open --raw ($data | path join chronology.json) | hash sha256))
    assert ($schedule.flights_ns == [0 250 1000 5000] and $schedule.modes == [Pipeline Mixed Turn])
    assert ($schedule.variants.6.shape == Shift and $schedule.variants.9.shape == Fresh)
    assert ($schedule.variants.6.price.page == 1024 and $schedule.variants.9.price.page == 1024)
    assert (($schedule.rows | length) == 112)
    for entry in ($schedule.rows | enumerate) {
        let i = $entry.index
        let id = (if $i < 48 {$i} else {$i - 48}) * 4 + 2
        assert ($entry.item.id == $id and $entry.item.transfer == ($i >= 48) and $entry.item.case == $i)
    }
    let original = raw $data price | from json
    let compact = raw $data compact-price | from json
    let plans = $original.rows | append $compact.rows | group-by {|r|
        [$r.pb $r.slow $r.replace $r.churn $r.allocation $r.whole_entry ($r.width? | default 0)] | to nuon
    } --to-table
    assert (($plans | length) == 320)
    let decisions = $plans | par-each --threads 6 --keep-order {|g|
        let p = $g.items.0
        let id = $p | select pb slow replace churn allocation whole_entry
        $id | merge (placements $g.items ($p.width? | default 0))
    }
    let masks = $decisions | get cases | flatten | each {|c|$c.masks | flatten} | flatten | uniq | sort
    let timed = $masks | par-each --threads 6 --keep-order {|m|scores $schedule false 6 $m}
    let epochs = $edge.joins.epochs | par-each --threads 4 --keep-order {|r|
        let transfer = $r.name | str starts-with 'transfer'
        let origin = if ($r.name | str ends-with 'Shift') {6} else {9}
        let t = scores $schedule $transfer $origin (if not $transfer {$ALL})
        assert ($t == $r.timeline)
        $r
    }
    assert (($epochs | length) == 4 and $masks == $timed.mask)
    let roots = [schedule price compact-price] | each {|n|{name:$n sha256:(raw $data $n | hash sha256)}} | transpose -ird
    {schema:'qoredb-select/joint/v1' qualification_evidence:false stages:$STAGES roots:$roots
        order:$edge.joins.order shapes:$SHAPES matched:$timed epochs:$epochs decisions:$decisions} | to json -r
}
