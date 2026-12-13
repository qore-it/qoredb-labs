#!/usr/bin/env nu
use std assert

def main [prior:path] {
    let rows = (open $prior)
    assert (($rows | length) == 12)
    let mean = ($rows | get close_us | into int | math sum) / 60.0
    let costs = ([40000 32] | each {|goal|
        let fraction = 1 - $goal / $mean
        {target_us:$goal, free_fraction:$fraction, grouped_fraction:($fraction / 0.75)}
    })
    let words = (0..7 | each {|n|
        let a = $n // 4
        let b = ($n // 2) mod 2
        let c = $n mod 2
        {history:[$a $a $b $c], fork:$a, latest:$c, delivered:[$a $b $c]}
    })
    let distinct = ($words | get history | uniq | length)
    let collapsed = ($words | get latest | uniq | length)
    assert ($distinct == 8 and $collapsed == 2)
    assert ($words.0.latest == $words.4.latest and $words.0.fork != $words.4.fork)
    print ({prior_us:$mean costs:$costs histories:$distinct last_only:$collapsed counterexample:[$words.0 $words.4]} | to nuon)
}
