use std assert

def stage [dir:path name:string] {open --raw ($dir | path join $"($name).out") | from json}
def pop [m:int] {$m | format bits | str replace -ar '[^1]' '' | str length}
def item-key [r:record] {
    [$r.layout $r.detach $r.pb $r.slow $r.scenario $r.replace $r.churn $r.unit $r.isolated] | to nuon
}

export def scores [schedule:record transfer:bool origin:int mask:any] {
    let x = $schedule.variants | get $origin
    let span = $schedule.rows | where transfer == $transfer | enumerate |
        where {|r|$transfer or (($mask | bits shr $r.index) mod 2 == 1)} |
        each {|e|
            assert ($e.item.id == 4 * $e.index + 2)
            $e.item.variants | get $origin
        }
    let n = $span | length
    let counts = $schedule.flights_ns | enumerate | each {|f|
        let by_price = $x.ns | enumerate | each {|generation|
            let cost = $generation.item + $f.item
            let k = $generation.index
            let v = $span | each {|s|
                {p:($cost <= $s.limit.0) m:($cost <= $s.limit.1) t:($cost <= $s.limit.2)
                    online:(((($s.fill | get $f.index) | bits shr $k) mod 2) == 1)}
            }
            {result:[($v | where p | length) ($v | where m | length) ($v | where t | length) ($v | where online | length)]}
        }
        let measured = $by_price | skip 1 | get result
        let hits = 0..3 | each {|i|$measured | each {|row|$row | get $i} | math sum}
        let served = 0..3 | each {|i|$measured | where {|row|($row | get $i) == $n} | length}
        {flight:$f.item model:$by_price.0.result timed:$hits all_available:$served}
    }
    {mask:$mask calendars:$n counts:$counts}
}

def policy [q:record entries:list] {
    let s = $q.scores
    assert (($entries | length) == 14)
    assert ($s.cache_limits == ($entries | each {|c|{t:[$c.placement $c.kind $c.limit]}} | get t))
    for i in 0..6 {
        let union = $entries | each {|c|$c.masks | get $i} | reduce {|a,b|$a | bits or $b}
        let best = $entries | each {|c|pop ($c.masks | get $i)} | math max
        let winner = $entries | get ($s.winners | get $i)
        let m = $winner.masks | get $i
        assert (($s.best | get $i) == $m and (pop $m) == $best and $best == ($s.static | get $i))
        assert (($s.union | get $i) == $union and (pop $union) == ($s.free | get $i))
    }
    {key:(item-key ($q.policy | merge ($q | select unit isolated))) gains:($s.static != $s.free)}
}

export def joint [dir:path] {
    let j = stage $dir joint
    let schedule = stage $dir schedule
    let original = stage $dir price
    let diagnostic = stage $dir direct-price
    let candidates = [$original.rows $diagnostic.rows] | flatten | each {|r|
        let direct = 'standalone_catalog' in ($r | columns)
        let kind = if not $direct {'original'} else if $r.standalone_catalog {'standalone'} else {'fused'}
        let mask = $r.masks
        let joint = if $direct {[$mask.0 $mask.1 $mask.2 $mask.3 $mask.4 $mask.4 $mask.0]} else {
            [$mask.0 $mask.1 $mask.2 $mask.3 $mask.4 $mask.5 $mask.4]
        }
        {key:(item-key ($r | merge ($r.pack | select unit isolated))) masks:$joint
            placement:$r.placement kind:$kind limit:$r.all_limit}
    } | group-by key
    assert (($candidates | columns | length) == 960 and ($j.comparisons | length) == 960)
    let reviewed = $j.comparisons | each {|q|
        let key = item-key ($q.policy | merge ($q | select unit isolated))
        policy $q ($candidates | get $key)
    }
    assert (($reviewed.key | uniq | length) == 960)
    let masks = $original.rows.masks | append $diagnostic.rows.masks | flatten | uniq | sort
    assert ($masks == $j.matched.mask)
    let matched = $j.matched | par-each --threads 8 --keep-order {|v|
        let expected = scores $schedule false 6 $v.mask
        assert ($expected == $v)
        $expected
    }
    assert (($matched | length) == ($masks | length))
    for r in $j.epochs {
        let transfer = $r.name | str starts-with 'transfer'
        let origin = if ($r.name | str ends-with 'Shift') {6} else {9}
        let mask = if not $transfer {281474976710655}
        assert ($r.timeline == (scores $schedule $transfer $origin $mask))
    }
    let focus = $j.comparisons | where policy.pb == 2 and policy.slow == 25 and policy.scenario == Raw |
        where {|r|(($r.policy.layout == 'Log' and not $r.policy.detach) or
            ($r.unit == 512 and not $r.isolated and not $r.policy.churn and $r.policy.replace))} |
        each {|r|
            $r.policy | merge ($r | select unit isolated) | merge {fixed:$r.scores.static oracle:$r.scores.free}
        }
    let cases = $original.rows | where pb == 2 and slow == 25 and scenario == Raw and layout == Log and not detach |
        where pack.unit == 512 and not pack.isolated and not churn and replace | each {|r|
            {placement:$r.placement maximum_ppm:$r.all_limit storage:$r.pass
                resident:$r.resident_bytes lookup_bytes:$r.pack.memory_bps
                timed_cold:($matched | where mask == $r.masks.4 | get 0.counts.1.timed)}
        }
    {groups:($reviewed | length) gains:($reviewed | where gains | length)
        masks:($matched | length) order:$j.order scenarios:$j.stages
        epochs:$j.epochs focus:$focus original:$cases}
}
