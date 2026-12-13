#!/usr/bin/env nu
# Decimal bytes. Planning inputs, never a qualification result.
use std assert

def main [] {
    let ingest = 100_000_000
    let rate = $ingest * 1.064
    let usable = 8_000_000_000
    let growth = $ingest // 1000
    let deadline = 900
    let blackout = 30
    let cases = ([2 10] | each {|pb|
        let stored = $pb * 1e15 * 1.064
        let audit = 4 * $stored / (30 * 86400)
        let other = 200_000_000 + 4 * $rate + $stored * 0.001 / 86400
        [Follow Periodic Striped] | each {|arm|
            let age = if $arm == Follow {1} else {60}
            let missing = ($blackout + $age) * $rate
            let copy = $rate + $missing / ($deadline - $blackout)
            let lanes = if $arm == Striped {2} else {1}
            let per_sec = $growth * (1 + ($blackout + $age) / ($deadline - $blackout))
            [bounded whole] | each {|shape|
                let refill = if $shape == bounded {450e9} else {$stored}
                let total = $audit + $other + $copy + $refill / $deadline
                {
                    pb:$pb arm:$arm refill:$shape audit_gbs:($audit / 1e9)
                    steady_gbs:(($audit + $other + $rate) / 1e9)
                    missing_gb:($missing / 1e9) repair_gbs:($copy / 1e9)
                    read_gbs:($total / 1e9) with_reserve_gbs:($total / 0.8 / 1e9)
                    fits:($total <= $usable) scaled_fits:($total <= $usable * $pb / 2)
                    ordered_us:(800_000 / $per_sec) independent_us:(800_000 * $lanes / $per_sec)
                }
            }
        } | flatten
    } | flatten)
    assert (($cases | length) == 12)
    assert ($cases | all {|x| $x.fits == ($x.refill == 'bounded' and $x.pb == 2)})
    assert ($cases | all {|x| $x.scaled_fits == ($x.refill == 'bounded')})
    print ($cases | to tsv)
}
