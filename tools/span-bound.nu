#!/usr/bin/env nu
use std assert
use origin-check.nu verify-data

def threshold [width:int] {
    let histories = 0..7 | each {|votes|
        let marks = [1 2 4] | each {|bit|($votes bit-and $bit) != 0}
        let chosen = if ($marks | where $it == true | length) >= 2 {$width} else {0}
        {votes:$votes selected:$chosen}
    }
    let views = [1 2 4] | each {|loss|
        let visible = 7 bit-xor $loss
        let observations = $histories | each {|h|$h | insert seen ($visible bit-and $h.votes)}
        $observations | group-by seen --to-table | each {|g|
            let h = $g.items
            assert (($h | length) == 2 and ($h.0.votes bit-xor $h.1.votes) == $loss)
            {missing:$loss seen:$h.0.seen worlds:$h.votes selected:$h.selected
                gap:(($h.selected | math max) - ($h.selected | math min))}
        }
    } | flatten
    let ambiguous = $views | where gap > 0
    assert (($views | length) == 12 and ($ambiguous | length) == 6)
    {width:$width views:($views | length) maximum:($views.gap | math max) ambiguous:$ambiguous}
}

export def ceiling [data:path] {
    let source = open --raw ($data | path join span-bound.json)
    let plan = $source | from json
    let text = open --raw ($data | path join bound.out)
    let checked = verify-data $plan $source ($text | from json) $text
    let work = open ($data | path join span-plan.json)
    let old = open ($data | path join admission.nuon)
    let cases = open ($data | path join capacity.tsv) | where arm == Both
    let cycle = $cases | each {|r|$r.writer // $r.groups} | math min
    assert ($cycle == $old.prior_minima.mean_ack and $cycle // 1000 == $plan.cycle_us)
    assert ($old.evidence == $work.previous_sha256 and $work.task == $plan.task)
    assert ($work.growth_bps == $plan.payload_bytes_per_second and $work.reserve_pct == $plan.reserve_percent)
    assert ($work.max_unresolved == 8 and $work.max_unresolved == $plan.recovery_positions)
    assert ($checked.verified and $checked.passing == [] and $checked.layouts.guaranteed == [8 8 32])
    let widths = [1888 1000 500] | each {|bytes|
        let single = $bytes * (100 - $work.reserve_pct) * 10000000 // $work.growth_bps
        let positions = ($plan.cycle_us * 1000 + $single - 1) // $single
        {bytes:$bytes required_at_12065us:$positions steps:(($positions + 7) // 8)
            at_8_ns:($single * 8) at_4_ns:($single * 4)}
    }
    assert ($widths == $old.conditional and $widths.0.required_at_12065us == $checked.required_positions)
    let outcomes = [4 8 9 32] | each {|n|threshold $n}
    assert ($outcomes.maximum == [4 8 9 32])
    assert ($outcomes.2.ambiguous | all {|x|$x.selected == [0 9] and $x.gap > $work.max_unresolved})
    {schema:'qoredb-span/ceiling/v1' solver:$checked widths:$widths threshold:$outcomes
        prior_mean_ns:$cycle conditional_only:true qualification_evidence:false}
}

def main [data:path] {ceiling $data | to json -r}
