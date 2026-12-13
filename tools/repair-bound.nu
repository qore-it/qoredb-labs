use std assert

def price [p:record pct:int credit:bool a:float] {
    let h = $p.growth * 86400
    let c = $p.history_bytes - $h
    let slow = $p.pb * 8000000 * $pct
    let output = $a * $c
    let missing = ($c - $output) / 604800
    let r = ([$missing ($slow * 2)] | math min) / 2
    let cold_reads = ([($output / 604800) (2 * $missing - $r)] | math max)
    let node = $output + $h
    let reads = $p.reads_bps - $p.audit_bps - $p.repair_bps + $p.growth + ($h / 604800) + $cold_reads
    let writes = $p.writes_bps - $p.repair_bps + (4 * $a * $p.growth) + ($node / 604800)
    let audit = $node / 648000 - (if $credit { $cold_reads * 7 / 30 } else { 0 })
    $reads + $writes + $audit
}

export def verify-bound [mix:path rates:path cut:path] {
    let p = open docs/research/repair-plan.json
    let prior = (open --raw $mix | from json | get costs)
    let concrete = (open --raw $rates | from json | get rows | where reuse_pct == 0)
    let r = (open --raw $cut | from json)
    assert ($r.schema == "qoredb-repair/cut/v1" and not $r.qualification_evidence)
    assert ($r.plan_sha256 == (open --raw docs/research/repair-plan.json | hash sha256))
    assert ($r.extension_sha256 == (open --raw docs/research/repair-cut.md | hash sha256))
    assert ($r.mix_sha256 == $p.mix_sha256 and ($r.rows | length) == 2304)
    let checked = ($prior | enumerate | each {|item|
        let v = $item.item
        let c = $v.history_bytes - $v.growth * $p.hot_seconds
        let options = ($concrete | slice (($item.index * 15)..($item.index * 15 + 14)))
        $p.helper_percent | enumerate | each {|g|
            let pct = $g.item
            let slow = $pct * $v.pb * 8000000 * $p.repair_seconds
            let corners = ([0.5 0.6 1.0 ((2 - $slow / $c) / 3) (1 - 2 * $slow / $c)] | where {|a| $a >= 0.5 and $a <= 1})
            [false true] | enumerate | each {|mode|
                let credit = $mode.item
                let i = $item.index * 6 + $g.index * 2 + $mode.index
                let x = $r.rows | get $i
                assert ([$x.id $x.pb $x.slow_pct $x.credit $x.timing $x.cold_bytes] == [$v.id $v.pb $pct $credit $v.probe $c])
                let prices = ($corners | each {|a| price $v $pct $credit $a})
                let minimum = $prices | math min
                let fraction = $x.sixths / (6 * $c)
                let attained = price $v $pct $credit $fraction
                let rational = ($x.numerator | into float) / ($x.denominator | into float)
                for n in [$attained $rational] {
                    assert ((($n - $minimum) | math abs) < 0.001)
                }
                assert ($fraction >= 0.5 and $fraction <= 1 and $x.min_bps >= $minimum - 0.001 and $x.min_bps < $minimum + 1.001)
                let grid = price $v $pct $credit ($x.grid_k / 1200)
                assert ($x.grid_k >= 600 and $x.grid_k <= 1200 and $grid >= $minimum - 0.001)
                assert ($x.grid_bps >= $grid - 0.001 and $x.grid_bps < $grid + 1.001)
                assert ($x.excluded == ($minimum > 4000000000 * $v.pb))
                let measured = ($options | where slow_pct == $pct | each {|o|
                    assert ($o.pb == $v.pb and $o.id == $v.id)
                    $o.read + $o.write - (if $credit {$o.audit_overlap | math sum} else {0})
                })
                assert (($measured | length) == 5 and ($measured | math min) >= $x.min_bps)
                {pb:$v.pb slow:$pct credit:$credit excluded:$x.excluded possible:($v.probe and not $x.excluded) rate:$x.min_bps gap:(($measured | math min) - $x.min_bps)}
            }
        } | flatten
    } | flatten)
    assert (($checked | length) == 2304)
    $checked | group-by pb slow credit --to-table | each {|g|
        let t = $g.items
        {pb:$g.pb slow:$g.slow credit:$g.credit excluded:($t | where excluded | length)
         timing_not_excluded:($t | where possible | length) floor:($t | get rate | math min)
         ceiling:($t | get rate | math max) max_gap:($t | get gap | math max)}
    }
}
