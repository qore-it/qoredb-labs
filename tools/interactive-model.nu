#!/usr/bin/env nu
# All four-client words over two siblings with two keys each.
use std assert

def main [] {
    let words = (0..4095 | each {|word|
        mut changed = []
        mut reads = []
        mut previous = []
        mut accepted = 0
        mut levels = [0 0 0 0]
        for i in 0..3 {
            let code = ($word // (8 ** $i)) mod 8
            let base = 2 * ($code // 4)
            let read = $base + (($code // 2) mod 2)
            let write = $base + ($code mod 2)
            $reads = ($reads | append $read)
            $previous = ($previous | append $base)
            let depth = 1 + ($levels | get $read)
            let level = ([$depth ($levels | get $write)] | math max)
            $levels = ($levels | update $write $level)
            if $read not-in $changed {
                $changed = ($changed | append $write)
                $accepted += 1
            }
        }
        let coarse = ($previous | uniq | length)
        assert ($accepted >= $coarse)
        {coarse:$coarse exact:$accepted saved:($accepted - $coarse) probes:($reads | uniq | length) levels:($levels | math max)}
    })
    assert (($words | length) == 4096)
    print ({
        words:($words | length)
        different:($words | where saved > 0 | length)
        branch_commits:($words | get coarse | math sum)
        exact_commits:($words | get exact | math sum)
        serial_probes:(4 * ($words | length))
        shared_probes:($words | get probes | math sum)
        dependency_depth:($words | group-by levels | items {|k,g| {levels:$k words:($g | length)}} | sort-by levels)
    } | to nuon)
}
