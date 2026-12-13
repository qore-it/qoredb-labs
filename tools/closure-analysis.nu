#!/usr/bin/env nu
use std assert

def span [data: list, field:string] {
    let numbers = ($data | get $field)
    [($numbers | math min) ($numbers | math max)]
}

def arm [rows: list] {
    let calls = ($rows | get closes | flatten)
    let costs = ($rows | get costs)
    let sum = {|key| $costs | get $key | math sum}
    let range = {|key| span $costs $key}
    assert (($calls | length) == 64)
    {
        mode:$costs.0.mode pass:($costs | where pass == 'true' | length)
        median_us:($calls | math median) worst_us:($calls | math max)
        within:(do $sum within) reply_us:($costs | get reply_us | math max)
        completed:(do $sum completed) acked:(do $sum acked) installed:(do $sum installed)
        copied:(do $sum copied) pressure:(do $sum pressure)
        worker_us:(do $range worker_max_us) vote_us:(do $range vote_max_us)
        takeover_us:(do $range takeover_us) switch_us:(do $range switch_us)
        learner_us:(do $range learner_us) copy_us:(do $range copy_us)
        peak_gap_us:(do $range max_gap_us) full_us:(do $range maintenance_total_us)
        build_us:(do $sum build_us) overlap_us:(do $sum overlap_us)
        authority_frames:(do $range authority) learner_frames:(do $range learner)
        total_frames:(do $range frames)
    }
}

def compare [block: list] {
    let controls = ($block | where mode in [Recorded Overlap])
    let fast = ($controls | sort-by sum_close_us | first)
    let cheap = ($controls | sort-by worker_max_us | first)
    let carry = ($block | where mode == Carry | first)
    let frontier = ($block | where mode == Frontier | first)
    {
        burst:$carry.burst hot:$carry.hot fast:$fast.mode cheap:$cheap.mode
        close_saved:(1 - $carry.sum_close_us / $fast.sum_close_us)
        occupation_saved:(1 - $carry.worker_max_us / $cheap.worker_max_us)
        frontier_penalty:($frontier.authority / $carry.authority - 1)
        carry_vs_frontier:($carry.sum_close_us / $frontier.sum_close_us)
    }
}

def main [verified: path] {
    let raw = (open --raw ($verified | path join cases.ndjson) | lines | each {|l| $l | from json})
    let costs = (open ($verified | path join costs.tsv))
    assert (($raw | length) == 16 and ($costs | length) == 16)
    let cases = ($raw | enumerate | each {|i|
        let c = ($costs | get $i.index)
        let closes = ($i.item.calls | each {|a| $a.ack - $a.submitted})
        assert ($c.mode == $i.item.cell.mode and ($closes | math sum) == $c.sum_close_us)
        let authority = $c.ledger_frames + $c.body_frames
        let learner = $c.learner_ledger + $c.learner_body + $c.learner_projection
        let frames = $authority + $learner + $c.projection_frames
        {closes:$closes costs:($c | merge {authority:$authority learner:$learner frames:$frames})}
    })
    let arms = ($cases | group-by costs.mode | values | each {|x| arm $x})
    let blocks = ($cases | get costs | chunks 4 | each {|x| compare $x})
    let fastest = ($costs | get vote_max_us | math min) / 16
    let duty = ($costs | get worker_max_us | math min) / 64
    # Optimistically grant 1,000 useful bytes to every position, even aborts.
    let budget = 1_000_000 * 0.8 * 1000 / 100_000_000
    print ({
        arms:$arms blocks:$blocks
        planning:{
            budget_us:$budget min_observed_duty_us:$duty min_vote_us_per_group:$fastest
            four_positions_us:($fastest / 4) eight_at_same_cost_us:($fastest / 8)
            required_positions_at_same_cost:(($fastest / $budget) | math ceil)
        }
    } | to nuon)
}
