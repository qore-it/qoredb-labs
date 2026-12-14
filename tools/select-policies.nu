use std assert

def stage [d:path name:string] {open --raw ($d | path join $"($name).out") | from json}
def key [q:record] {
    [$q.pb $q.slow $q.allocation $q.churn $q.replace $q.whole_entry ($q.width? | default 0)] | to nuon
}

def verify [q:record rows:list populations:record] {
    let compact = $q.width != 0
    let static = if $compact {[Ticks Steps]} else {[Flat Log Switch]}
    let n = $static | length
    assert ($q.policies == ($static | append [causal free]))
    assert ($q.cases.shape == [Clock Shuffle Reverse Corrections Ties Gaps])
    for sample in $q.cases {
        let candidates = $rows | where shape == $sample.shape
        let policy = if $compact {
            let a = $candidates | where layout == Ticks | get 0.directory.route_bytes
            let b = $candidates | where layout == Steps | get 0.directory.route_bytes
            if $a <= $b {'Ticks'} else {'Steps'}
        } else if $sample.shape == Clock {'Formula'} else {'Switch'}
        assert ($sample.choice == $policy)
        assert (($sample.masks | length) == $n + 2)
        let best = $sample.masks | get $n
        assert ($best == ($sample.masks | get ($n + 1))) "free selection not matched"
        for candidate in $candidates {
            let v = $candidate.fixed ++ $candidate.extra ++ $candidate.cache ++ $candidate.adversarial
            if $candidate.layout in $static {
                assert ($v == ($sample.masks | get ($static | enumerate | where item == $candidate.layout | get 0.index)))
            }
            if $candidate.layout == $policy {assert ($v == $best)}
            for t in 0..19 {
                let m = $v | get $t
                assert (($m | bits and ($best | get $t)) == $m) "lost eligible calendar"
            }
        }
    }
    let actual = $q.policies | enumerate | each {|p|
        let counts = 0..19 | each {|t|
            $q.cases | each {|r|
                let m = $r.masks | get $p.index | get $t
                $populations | get ($m | into string)
            } | math sum
        }
        assert ($counts == ($q.counts | get $p.item))
        {name:$p.item coverage:$counts}
    }
    let gains = 0..19 | each {|t|
        let fixed = $actual | where name in $static | each {|r|$r.coverage | get $t} | math max
        let g = ($q.counts.free | get $t) - $fixed
        assert ($fixed == ($q.fixed | get $t) and $g >= 0)
        assert (($q.gains | get $t) == {oracle:$g causal:$g unexplained:0})
        $g
    }
    {width:$q.width improvements:($gains | where $it > 0 | length) largest:($gains | math max)}
}

def clocks [schedule:record item:record] {
    let ids = 0..47 | where {|n|(($item.mask | bits shr $n) mod 2) == 1}
    assert (($ids | length) == $item.calendars)
    let bounds = $ids | each {|i|
        let row = $schedule.rows | get $i
        assert ($row.id == 4 * $i + 2 and not $row.transfer)
        $row.variants.6
    }
    let tests = $schedule.flights_ns | enumerate | each {|f|
        let results = $schedule.variants.6.ns | enumerate | each {|n|
            let amount = $n.item + $f.item
            let solved = 0..2 | each {|k|$bounds | where {|v|($v.limit | get $k) >= $amount} | length}
            let online = $bounds | where {|v|((($v.fill | get $f.index) | bits shr $n.index) mod 2) == 1} | length
            {hits:($solved | append $online)}
        }
        let used = $results | skip 1
        {flight:$f.item model:$results.0.hits
            timed:(0..3 | each {|i|$used | each {|n|$n.hits | get $i} | math sum})
            all_available:(0..3 | each {|i|$used | where {|n|($n.hits | get $i) == $item.calendars} | length})}
    }
    assert ($item.counts == $tests)
    {mask:($item.mask | into string) count:$item.calendars}
}

export def policies [d:path] {
    let j = stage $d joint
    let edge = open ($d | path join edge.json)
    let schedule = stage $d schedule
    assert ($j.epochs == $edge.joins.epochs and $j.order == $edge.joins.order)
    let pop = $j.matched | par-each --threads 6 {|m|clocks $schedule $m} | transpose -ird
    let grid = (stage $d price).rows | append (stage $d compact-price).rows | group-by {|r|key $r}
    assert (($grid | columns | length) == 320 and ($j.decisions | length) == 320)
    assert (($j.decisions | each {|r|key $r} | uniq | length) == 320)
    let outcomes = $j.decisions | par-each --threads 6 {|r|
        verify $r ($grid | get (key $r)) $pop
    }
    let stats = $outcomes | group-by width --to-table | sort-by width | each {|s|
        {width:($s.width | into int) scenarios:(20 * ($s.items | length))
            better:($s.items.improvements | math sum) max_gain:($s.items.largest | math max)}
    }
    let focus = $j.decisions | where pb == 2 and slow == 25 and replace and not churn and allocation == 512 and whole_entry |
        each {|r|{width:$r.width choices:$r.cases.choice fixed:$r.fixed causal:$r.counts.causal}}
    {ok:true groups:($outcomes | length) stages:$j.stages stats:$stats focus:$focus epochs:$j.epochs
        matched:$j.matched extra_oracle:0}
}
