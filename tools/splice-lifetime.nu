use std assert

def pop [x:int] {
    $x | format bits | str replace -ar '[^1]' '' | str length
}

def frontier [hot:record costs:record] {
    assert (($hot.variants | length) == 20 and ($costs.stats | length) == 20)
    $hot.variants | zip $costs.stats | each {|pair|
        let v = $pair.0
        let p = $v.price
        let s = $pair.1
        assert ($v.shape == $s.shape and $p.page == $s.page)
        assert ($p.inherited_bytes == $s.kept_bytes and $p.opened_bytes == $s.opened_bytes)
        assert ($s.kept_bytes + $s.fragment_bytes + $s.removed_bytes == 100000)
        assert ($s.literal_bytes == $p.literal_bytes and $p.new_nodes == $s.new_nodes)
        assert ($p.new_merges == $s.merges and $s.tree_bytes == $p.base_index_bytes)
        assert ($p.old_merges == ([$s.opened_leaves $s.kept_summaries $s.dropped_summaries] | math sum) - (if $s.shape == Fresh {0} else {1}))
        assert ($p.proof_bytes == $s.proof_old_bytes and $p.body_hashed == $s.fragment_bytes + $s.literal_bytes + $s.opened_bytes)
        let open_hash = 160 * $s.opened_leaves + $s.opened_bytes // 2
        let work = 160 + 160 + ($p.command_bytes + 1) // 2 + $open_hash + 128 * $p.old_merges + $s.work_ns
        assert ($p.site_ns == $work)
        {page:$p.page shape:$s.shape t:$s.tree_bytes added:$s.new_node_bytes c:$p.command_bytes
            h:($p.command_bytes - $s.literal_bytes) proof:$p.proof_bytes}
    }
}

def check-row [r:record cost:record] {
    assert ($r.shape == $cost.shape and $r.page == $cost.page)
    let s = $r.star
    let full = $r.shape == Fresh
    let image = $r.layout == Image or $full
    let withdraw = $r.detach and not $image
    let n = if $full {1} else {$r.siblings}
    let v = if $r.scenario == Raw or $full {100000} else {62500}
    let base = if $full {0} else {$v + $cost.t}
    let after = $v + $cost.t + $cost.h
    let child = if $image {$after} else if $r.layout == Log {$cost.c} else {$cost.c + $cost.added}
    let need = if $withdraw {$after} else {$child}
    assert ($s.versions == (if $full {1} else {$n + 1}) and $s.proof_bytes == $cost.proof)
    assert ($s.base_bytes == $base and $s.child_bytes == $child and $s.child_after_detach == $need)
    assert ($s.cold_bytes == $base + $n * $need and $s.command_bytes == $cost.c)
    assert ($s.detached_per_site == (if $withdraw {$n * (100000 + $cost.t)} else {0}))
    assert ($s.switch_peak == $base + $n * $child + $s.detached_per_site)
    let primary = if $withdraw or $image {$s.cold_bytes} else {$base + $n * ($v + $child - $s.literal_bytes)}
    assert ($s.protected_no_credit == $primary)
    assert (($r.groups | get bulk) == [9 5 1])
    for g in $r.groups {
        let small = (10 - $g.bulk) * (if $r.scenario == Raw {100000} else {62500})
        let bodies = [$primary $s.cold_bytes] | each {|b|$small + ($b * $g.bulk + $s.versions - 1) // $s.versions}
        assert ($g.bodies == $bodies and $bodies.0 >= $bodies.1)
        assert ($g.hot_rate == 100 * $g.bulk * $s.hot_delta)
        assert ($g.site_write == 100 * $g.bulk * $s.owner_write)
        assert ($g.extra_packets == $s.data_packets + $s.metadata_packets - 1)
    }
    let expected = if $r.pb == 2 and $r.scenario == Raw {if $r.slow == 25 {40} else {44}} else {48}
    assert ((pop $r.prior) == $expected and ($r.masks | length) == 4)
    for i in 0..3 {
        let m = $r.masks | get $i
        let last = $r.case190 | get $i
        let b = $last.1
        let passes = ($b.read + $b.write <= 4000000000 * $r.pb and $b.ingress <= 1800000000 * $r.pb
            and $b.target <= 1920000000 * $r.pb and $b.source <= 1280000000 * $r.pb
            and $b.link.0 <= 800000000 * $r.pb and $b.link.1 <= 8000000 * $r.pb * $r.slow)
        assert ($m >= 0 and $m < (1 | bits shl 48) and (pop $m) == ($r.pass | get $i))
        assert ($last.0 == $i and $b.fits == $passes and $b.fits == (($m | bits shr 47) == 1))
        assert ($b.query == 457812500 * (if $i < 2 {$r.groups.2.extra_packets + 1} else {1}))
        if $i < 2 {
            let oracle = $r.case190 | get ($i + 2) | get 1
            assert ($b.read - $oracle.read == $b.query - $oracle.query and $b.write == $oracle.write)
            assert (($m | bits and ($r.masks | get ($i + 2))) == $m)
        }
    }
    assert (($r.masks.0 | bits and $r.prior) == $r.masks.0 and ($r.masks.2 | bits and $r.prior) == $r.masks.2)
}

def masks [v:record index:int calendars:list] {
    let thresholds = $calendars | enumerate | each {|e|
        let t = $e.item.variants | get $index
        let bit = 1 | bits shl $e.index
        {bit:$bit server:$t.limit.0 mixed:$t.limit.1 turn:$t.limit.2 fill:$t.fill.1}
    }
    let by_price = $v.ns | enumerate | each {|q|
        let price = $q.item + 250
        [server mixed turn fill] | each {|mode|
            $thresholds | each {|c|
                let selected = if $mode == fill {(($c.fill | bits shr $q.index) mod 2) == 1} else {($c | get $mode) >= $price}
                if $selected {$c.bit} else {0}
            } | math sum
        }
    }
    {masks:$by_price}
}

def summary [r:record masks:list] {
    let s = $r.star
    let bill = $r.case190.3.1
    let margin = $r.pb * 4000000000 - $bill.read - $bill.write
    let same = $r.masks | each {|available|
        let hit = $masks | each {|times|$times | each {|m|pop ($m | bits and $available)}}
        let measured = 0..3 | each {|i|$hit | skip 1 | each {|h|$h | get $i} | math sum}
        {model:$hit.0 timed:$measured}
    }
    $r | select pb slow scenario page shape layout siblings detach | merge {
        storage:$r.pass joint:$same bytes:$s.cold_bytes peak:$s.switch_peak
        reads:($s.data_packets + $s.metadata_packets)
        shared_headroom_190:$margin
        extra_query_limit_ppm:(if $margin >= 0 and $r.groups.2.extra_packets > 0 {
            [1000000 ($margin * 1000000 // (457812500 * $r.groups.2.extra_packets))] | math min
        })
    }
}

export def lifetime [data:path] {
    let costs = open --raw ($data | path join cost.out) | from json
    let sched = open --raw ($data | path join schedule.out) | from json
    assert ($costs.schema == 'qoredb-splice/cost/v1' and $costs.prior_bills == 384 and not $costs.qualification_evidence)
    assert ($costs.plan_sha256 == $sched.plan_sha256 and $sched.flights_ns.1 == 250)
    assert (($costs.rows | length) == 2880 and $costs.order == [Primary Substitution PrimaryOracle SubstitutionOracle])
    let stats = frontier $sched $costs
    let calendar = $sched.rows | where not transfer
    let tests = $sched.variants | enumerate | par-each --threads 6 --keep-order {|e|masks $e.item $e.index $calendar}
    let rows = $costs.rows | enumerate | par-each --threads 8 --keep-order {|e|
        let i = $e.index // 144
        let r = $e.item
        check-row $r ($stats | get $i)
        assert ($r.layout == ([Log Tree Image] | get (($e.index // 48) mod 3)))
        assert ($r.siblings == ([1 8 64] | get (($e.index // 16) mod 3)))
        assert ($r.detach == (($e.index // 8) mod 2 == 1))
        assert ($r.pb == ([2 10] | get (($e.index // 4) mod 2)))
        assert ($r.slow == ([100 25] | get (($e.index // 2) mod 2)))
        assert ($r.scenario == ([Raw Blend] | get ($e.index mod 2)))
        $r | select pb slow scenario shape page layout siblings detach pass | merge {index:$i}
    }
    assert (($rows | length) == 2880)
    let totals = $rows | group-by pb slow scenario --to-table | sort-by pb slow scenario | each {|g|
        let v = $g.items
        let summary = 0..3 | each {|i|
            let sums = $v | each {|r|$r.pass | get $i}
            {best:($sums | math max) all:($sums | where {|n|$n == 48} | length)}
        }
        $g | reject items | merge {n:($v | length) scores:$summary}
    }
    let selected = $costs.rows | enumerate | where {|e|
        let r = $e.item
        (($r.layout == 'Log' and $r.page == 1024 and $r.siblings == 8 and not $r.detach)
            or ($r.page == 1024 and $r.shape == 'Shift' and $r.scenario == 'Raw' and $r.pb == 2))
    } | each {|e|summary $e.item ($tests | get ($e.index // 144) | get masks)}
    {checked:($rows | length) calendars:48 prior_bills:$costs.prior_bills order:$costs.order
        totals:$totals flight_ns:250 mode_order:[Pipeline Mixed Turn Fill] slices:$selected}
}
