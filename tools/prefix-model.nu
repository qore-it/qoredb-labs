use std assert

export def clocks [family:string rows:list audit:list spec:record] {
    let n = match $family {primary => $spec.primary, fresh => $spec.transfer}
    assert (($rows | length) == $n and ($audit | length) == $n)
    let all = ($rows | enumerate | each {|e|
        let row = $e.item
        let tested = $audit | get $e.index
        assert ($tested.id == $e.index and $row.id == $e.index)
        assert (($tested.results | get mode) == $spec.modes)
        $tested.results | enumerate | each {|m|
            let p = $m.item
            let ns = $p.best.step? | default (-1)
            assert (($p.probe != null) == ($ns >= $spec.probe_ns))
            let path = $p.probe
            if $path != null {
                assert ($path.max_reply.0 <= 1000000 and $path.max_reply.1 <= 8000000)
                assert ($path.held <= 1000000 and $path.private <= 8)
                assert ($path.authority == $path.waves * 40000)
                assert ($path.work + $path.authority - $path.overlap <= $path.end)
                if $p.mode in [Cut Fold Stream Free] {assert ($path.overlap == 0)}
                if $p.mode in [Solo Cut Public Client Turn] {assert ($path.shared_hot == 0)}
                if $p.mode in [Client Turn] and $row.case.hot {
                    assert ($path.gated == ($row.case.small // 4) - 1)
                }
            }
            {
                id:$row.id arm:$row.case.arm small:$row.case.small hot:$row.case.hot burst:$row.case.burst joint:$row.case.joint
                mode:$p.mode ns:$ns probe:($path != null) checks:$p.checks
                immediate:($p.timers.0? != null) timed:($p.timers.1? != null)
                timers:($p.timers | length) work:$path.work? authority:$path.authority?
                private:$path.private? overlap:$path.overlap? shared:$path.shared_hot?
            }
        }
    } | flatten)
    let totals = ($all | group-by mode --to-table | each {|g|
        let a = $g.items
        let fits = $a | where probe
        {
            family:$family mode:$g.mode cases:($a | length)
            impossible:($a | where ns < 0 | length)
            at8:($a | where ns >= 8000 | length) at16:($a | where ns >= 16000 | length)
            probe:($fits | length) at64:($a | where ns >= 64000 | length)
            immediate:($a | where immediate | length) timed:($a | where timed | length)
            reverse:($a | get checks | math sum) timers:($a | get timers | math sum)
            overlap_ns:($fits | each {|r|$r.overlap} | append 0 | math sum)
            matched_work_ns:($fits | each {|r|$r.work} | append 0 | math sum)
            matched_authority_ns:($fits | each {|r|$r.authority} | append 0 | math sum)
        }
    })
    {profile:$all totals:$totals}
}

export def ablation [stripe:record tied:record] {
    assert ($tied.bulk_only_ns == [81600 80200 80200])
    assert (($stripe.rows | length) == 112 and ($tied.rows | length) == 112 and ($stripe.storage | length) == 384)
    let entries = ($stripe.rows | enumerate | each {|i|
        let r = $i.item
        let t = $tied.rows | get $i.index
        assert ($r.id == $t.id and $r.family == $t.family)
        assert (($r.widths | get k) == [1 2 4 8])
        $r.widths | enumerate | each {|w|
            let timer = ($t.fill | get $w.index)
            let obs = $w.item.results
            let exact = $obs.0 != null
            if not $exact {assert ($timer == null)}
            let k = $w.item.k
            let fee = if $k == 1 {0} else {64 * $k}
            assert ($w.item.fee == $fee and $w.item.ns == ($fee + 160 + 100000 // $k))
            {
                family:$r.family id:$r.id limit:$r.limit_ns k:$k exact:$exact turn:($obs.1 != null)
                mixed:($obs.2 != null) greedy:($obs.3 != null) lead:($obs.4 != null) fill:($timer != null)
                delay_possible:($k == 8 and $t.exact != null) delay_fill:($k == 8 and $t.delayed != null)
            }
        }
    } | flatten)
    let summary = ($entries | group-by family k --to-table | each {|group|
        let r = $group.items
        {
            family:$group.family k:$group.k cases:($r | length) tightest:($r | get limit | math min)
            exact:($r | where exact | length) turn:($r | where turn | length) mixed:($r | where mixed | length)
            greedy:($r | where greedy | length) lead:($r | where lead | length) fill:($r | where fill | length)
            lead_gain:($r | where lead and not greedy | length) lead_loss:($r | where greedy and not lead | length)
            fill_gain:($r | where fill and not greedy | length) fill_loss:($r | where greedy and not fill | length)
            delay_possible:($r | where delay_possible | length) delay_fill:($r | where delay_fill | length)
        }
    })
    let priced = ($stripe.storage | each {|c|
        let i = $c.id // 4
        $c.allowed | enumerate | each {|b|
            let point = $entries | get ($i * 4 + $b.index)
            assert ($point.id == $c.id and $point.family == primary)
            let metrics = ([exact turn mixed greedy lead fill] | each {|name|
                {name:$name fits:($b.item and ($point | get $name))}
            } | transpose -ird)
            {pb:$c.pb shape:$c.shape slow:$c.slow k:$point.k id:$c.id allowed:$b.item} | merge $metrics
        }
    } | flatten | group-by pb shape slow k --to-table | each {|g|
        let r = $g.items
        assert (($r | length) == 48 and ($r | get id | uniq | length) == 48)
        $g | reject items | merge ([allowed exact turn mixed greedy lead fill] | each {|key|
            {name:$key n:($r | get $key | where {|v| $v} | length)}
        } | transpose -ird)
    })
    {entries:$entries summary:$summary priced:$priced}
}

export def critical [dir:path] {
    let original = open ($dir | path join proofs primary 190.json)
    let proof = open ($dir | path join stripe-proofs primary-190.json)
    let jobs = $original.0.lanes.0
    let first = $jobs | where at_ns == 0
    let two = $jobs | where at_ns <= 900000
    assert (($first | length) == 180 and ($two | length) == 360 and $first.4.after_other == 1)
    let chains = ($first | where hot | length)
    let quartet = (($first | slice 4..7 | get serial_ns | math sum) * 5 // 4)
    assert ($chains == 45 and $quartet == 14630)
    let start = $first.0.by_ns
    let later = $two.359.by_ns
    let partial = $start - 24 * 40000 - $quartet
    let full = $later - 46 * 40000 - 3 * $quartet
    let prior = $later - 47 * 40000
    let limit = ([$partial $full $prior] | math max) * 4 // 5
    assert ($proof.0 == $limit and $proof.1.waves.23.end_ns == $start and $proof.1.waves.0.order == b)
    assert ($proof.1.waves.1.order == 'ssssssss')
    let fill = open ($dir | path join tie-proofs primary-190.json)
    assert ($fill.4 == null and $fill.5 == null)
    {
        deadline_ns:$start next_ns:$later quartet_ns:$quartet bulk_limit_ns:$limit
        bounds_ns:[$partial $full $prior] first_ns:$proof.1.waves.0.end_ns
        fill_slack_ns:($start - $fill.3.waves.23.end_ns)
        chain_floor_ns:($chains * (40000 + ($first.0.serial_ns * 5 // 4)) + ($chains - 1) * 8000)
        max_steps:($original.1 | each {|r|{mode:$r.0 bound:$r.1.step_ns?}} | transpose -ird)
    }
}

export def timings [samples:record limit:int] {
    assert (($samples.rows | length) == 128 and ($samples.controls | length) == 56)
    assert ($samples.controls | all {|c| $c.expected == $c.observed})
    $samples.rows | where not warmup | group-by k --to-table | sort-by k | each {|g|
        let k = $g.k
        let fee = if $k == 1 {0} else {64 * $k}
        let worker = $fee + 160 + 100000 // $k
        let r = $g.items
        let wall = $r.dispatch_ns
        assert (($r | length) == 31 and ($r | all {|x|$x.expectations_sha256 == $x.receipts_sha256 and $x.receipt_count == 2 * $k}))
        {
            k:$k n:($r | length) model_ns:$worker
            best_ns:($wall | math min) median_ns:($wall | math median) max_ns:($wall | math max)
            median_owner_max_ns:($r | each {|x|$x.owners_ns | math max} | math median)
            median_worker_sum_ns:($r.worker_sum_ns | math median) median_issue_ns:($r.issue_ns | math median)
            cpu25:($r | where dispatch_ns <= 25600 | length)
            overlap25:($r | where {|x|$x.dispatch_ns <= 25600 and $worker <= 25600} | length)
            serial25:($r | where {|x|$x.dispatch_ns + $worker <= 25600} | length)
            overlap:($r | where {|x|$x.dispatch_ns <= $limit and $worker <= $limit} | length)
            serial:($r | where {|x|$x.dispatch_ns + $worker <= $limit} | length)
        }
    }
}
