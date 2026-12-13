#!/usr/bin/env nu
use std assert

const quorums = [3 5 6 7]

def votes [mask:int] {
    [1 2 4] | where {|b| ($mask bit-and $b) != 0}
}

def main [costs:path] {
    let old = (open $costs | where mode == Suffix)
    assert (($old | length) == 4)
    let prices = ($old | each {|r|
        let vote = $r.voter_us / 48
        let learned = $r.learn_us / 48
        {cold:$r.cold hot:$r.hot mean_close_us:($r.sum_close_us / 16)
         vote_us:$vote learned_us:$learned exclusive_vote_per_position_us:($vote / 4)}
    })

    # The undecided value is an entire run, not independent slot winners.
    let schedules = (1..7 | each {|first|
        $quorums | each {|read|
            let keep = ($read bit-and $first) != 0
            0..7 | where {|v| ($v bit-and $read) == $v} | each {|second|
                $quorums | each {|last|
                    let latest = ($last bit-and $second) != 0
                    let original = ($last bit-and $first) != 0
                    let selected = if $latest {if $keep {"A"} else {"B"}} else if $original {"A"} else {"C"}
                    if $first in $quorums {assert ($selected == "A")}
                    if $second in $quorums {assert ($selected == (if $keep {"A"} else {"B"}))}
                    let common = ($last bit-and $first)
                    {chosen:($first in $quorums or $second in $quorums)
                     unsafe:($first in $quorums and $common not-in $quorums and not $latest)
                     competing:(not $keep and $original and $latest)}
                }
            } | flatten
        } | flatten
    } | flatten)
    let projection = (1..7 | each {|mask|
        [3 5 6] | each {|pair|
            {pair:$pair seen:($mask bit-and $pair) chosen:($mask in $quorums)}
        }
    } | flatten)
    let ambiguous = ($projection | group-by {|x| $"($x.pair)/($x.seen)"} | values | where {|v| ($v | get chosen | uniq | length) == 2})
    assert (($ambiguous | length) == 6)
    let counterexample = [1 5] | each {|mask| {accept:(votes $mask) seen:(votes ($mask bit-and 3)) chosen:($mask in $quorums)}}
    print ({
        schedules_per_width:($schedules | length)
        chosen:($schedules | where chosen | length)
        unsafe_if_discarded:($schedules | where unsafe | length)
        competing:($schedules | where competing | length)
        ambiguous:($ambiguous | length) counterexample:$counterexample
        previous:$prices
    } | to nuon)
}
