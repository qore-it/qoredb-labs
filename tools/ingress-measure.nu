use std assert

def content [dir:path stage:string] {
    open --raw ($dir | path join $"($stage).out") | from json
}

def replay [dir:path stage:string cmd:list<string>] {
    let r = (^timeout -k 10s 1800s ...$cmd | complete)
    assert ($r.exit_code == 0) $"($stage): ($r.stderr) ($r.stdout | str substring 0..120)"
    assert ($r.stdout == (open --raw ($dir | path join $"($stage).out"))) $"changed ($stage) transcript"
    $r.stdout | from json
}

def clock [rows:list limit:int] {
    $rows | group-by k pieces --to-table | sort-by k pieces | each {|g|
        let v = $g.items
        let first = $v | each {|r|$r.lanes | flatten | each {|l|$l.starts.0} | math max}
        let leaves = $v | each {|r|$r.lanes | flatten | get finish_ns | math max}
        let covered = $v | each {|r|$r.ready_ns | math max}
        let delta = $v | each {|r|$r.local_ns - $r.joined_ns}
        let timings = [issuer local joined resident] | each {|arm|
            let raw = $v | get $"($arm)_ns"
            let debit = $v | get $"($arm)_debit_ns"
            {arm:$arm min:($raw | math min) median:($raw | math median) max:($raw | math max)
                met:($raw | where {|t|$t <= $limit} | length)
                with_debit:($debit | where {|t|$t <= $limit} | length)}
        }
        assert (($v | length) == 31 and ($v.generation | uniq | length) == 31)
        {k:$g.k pieces:$g.pieces n:($v | length) timings:$timings
            workers:(3 * $g.k) last_start_median:($first | math median)
            last_start_late:($first | where {|t|$t > $limit} | length)
            best_leaf_barrier:($leaves | math min) best_owner_pair:($covered | math min)
            paired_delta_median:($delta | math median)
            local_faster:($delta | where {|t|$t < 0} | length)
            median_arm:($v.arm_ns | math median) median_setup:($v.prepare_ns | math median)
            median_prior:($v.resident_prepare_ns | math median)
            resident_with_read:($v | where {|r|$r.resident_debit_ns + 192 <= $limit} | length)}
    }
}

# Necessary, not sufficient: remove every small-job cost, retain finality and FIFO.
def relief [data:path rows:list] {
    let bound = (content $data boundaries).rows.47
    let file = $data | path join calendars 47.json
    assert ($bound.id == 190 and (open --raw $file | hash sha256) == $bound.proof_sha256)
    let plan = (open $file).0
    let jobs = $plan.lanes.0
    assert ($plan.width == 8 and $plan.reserve_percent == 20 and $plan.probe_ns == 32000)
    assert (($plan.lanes.1 | length) == 1 and $plan.lanes.1.0.ready_ns == 0)
    assert (($jobs | enumerate | where item.after_other == 1 | get index) == [4])
    let bursts = $jobs | group-by by_ns --to-table | sort-by by_ns | enumerate | each {|e|
        let b = $e.index + 1
        let j = $e.item.items
        let by = $e.item.by_ns
        assert (($j | length) == 180 and $by == 92000 + $b * 900000)
        let waves = 1 + (180 * $b - 4 + 7) // 8
        {by:$by waves:$waves slack:($by - $waves * 40000)}
    }
    assert (($bursts | length) == 10)
    let free_small = ($bursts.slack | math min) * 4 // 5
    let first = $jobs | where by_ns == $bursts.0.by
    let serial = $first | each {|j|($j.serial_ns * 5 + 3) // 4} | math sum
    let free_close = ($bursts.0.by - $serial) * 4 // 5
    let tests = $rows | group-by k pieces --to-table | sort-by k pieces | each {|g|
        let local = $g.items.local_debit_ns | sort
        let caps = [$local.0 $local.15 $local.30] | each {|t|
            let cost = ($t * 5 + 3) // 4
            let reserved = $bursts | each {|x|($x.by - $cost) // $x.waves} | math min
            $reserved * 4 // 5
        }
        {k:$g.k pieces:$g.pieces local:($local | where {|t|$t <= $free_small} | length)
            joined:($g.items.joined_debit_ns | where {|t|$t <= $free_small} | length)
            no_close:($local | where {|t|$t <= $free_close} | length)
            step_cap_best_median_worst:$caps}
    }
    {calendar:$bound.id bursts:$bursts free_small_ns:$free_small first_worker_ns:$serial
        free_close_ns:$free_close tests:$tests}
}

def counts [v:list] {
    {n:($v | length) late_only:($v | where none | length)
        first:($v | where first | length) any_one:($v | where any | length)
        all_pinned:($v | where all | length)}
}

def prices [v:list] {
    $v | group-by primary k pieces --to-table | sort-by primary k pieces | each {|g|
        $g | reject items | merge (counts $g.items)
    }
}

def deployments [rows:list] {
    let priced = $rows | where case < 48 | each {|r|
        $r.deployments | each {|s|
            let fits = $r.observed | where {|q|if $q.k == 8 {$s.k8} else {$s.k16}}
            $s | select pb shape slow | merge (counts $fits)
        }
    } | flatten
    assert (($priced | length) == 384)
    $priced | group-by pb shape slow --to-table | sort-by pb shape slow | each {|g|
        let totals = [n late_only first any_one all_pinned] | each {|k|
            {name:$k total:($g.items | get $k | math sum)}
        } | transpose -ird
        $g | reject items | merge $totals
    }
}

def placement [data:path result:record trials:list] {
    let grid = content $data boundaries | get rows
    let prices = $trials | select generation k pieces local_debit_ns resident_debit_ns resident_prepare_ns
    let overs = $result.rows | enumerate | par-each --threads 6 --keep-order {|e|
        let r = $e.item
        let b = $grid | get $e.index
        assert ($r.case == $e.index and $r.id == $b.id and ($r.observed | length) == 124)
        assert ($r.one_extra_bytes == 200000 and $r.full_extra_bytes == 200000 * $r.bulk)
        let limits = [$b.widths.1.limit.0 $b.widths.2.limit.0]
        let group = $r.observed | zip $prices | each {|pair|
            let q = $pair.0
            let t = $pair.1
            let cap = if $t.k == 8 {$limits.0} else {$limits.1}
            let all_cost = ($t.resident_prepare_ns * $r.bulk * 5 + 3) // 4
            let single_cost = ($t.resident_prepare_ns * 5 + 3) // 4
            assert ($q.generation == $t.generation and $q.k == $t.k and $q.pieces == $t.pieces)
            assert ($q.prior_ns == $single_cost and $single_cost <= 10000000 and $all_cost <= 10000000)
            assert ($t.resident_debit_ns + 192 < $t.local_debit_ns)
            assert ($q.none == ($t.local_debit_ns <= $cap) and $q.none == ($q.proofs.0 != null))
            assert ($q.all == ($t.resident_debit_ns + 192 <= $cap) and $q.all == ($q.proofs.3 != null))
            assert ($q.first == ($q.proofs.1 != null) and $q.any == ($q.first or $q.proofs.2 != null))
            assert ((not $q.none or $q.first) and (not $q.any or $q.all))
            let extra = if $q.first {0} else if $q.any {$q.proofs.2.0} else {$r.bulk - 1}
            $q | reject proofs | merge {
                primary:($r.case < 48) id:$r.id bulk:$r.bulk full_prior:$all_cost
                checks:((if $r.bulk == 1 {2} else {3}) + $extra)
            }
        }
        assert (($group.checks | math sum) == $r.solves)
        $group
    } | flatten
    assert (($overs | length) == 112 * 124)
    let by_bulk = $overs | group-by primary bulk --to-table | sort-by primary bulk | each {|g|
        $g | reject items | merge (counts $g.items)
    }
    {
        solves:($overs.checks | math sum) trials:($overs | length)
        prices:(prices $overs) by_bulk:$by_bulk deployments:(deployments $result.rows)
        max_prior_ns:($overs.full_prior | math max) max_one_ns:($overs.prior_ns | math max)
        primary:(counts ($overs | where primary)) transfer:(counts ($overs | where not primary))
        failures:($overs | where not first | select primary id bulk generation k pieces all)
    }
}

def physical [data:path bin:path profile:string protocol:string] {
    let io = content $data recovery
    let disk = $data | path join recovery
    assert ($io == (open ($disk | path join report.json)))
    assert ($io.plan_sha256 == $profile and $io.protocol_sha256 == $protocol and not $io.qualification_evidence)
    let checked = replay $data verified-recovery [($bin | path join ingress-recovery) verify $disk]
    assert ($checked.ok and $checked.cells == 30)
    for r in $io.rows {
        let decided = $r.cut in [One Both Reply]
        assert ($r.publisher.signal == 9 and $r.recovery1.signal == 9 and $r.publisher.owners_gone)
        assert ($r.recovery1.single_acceptance == $decided and not $r.recovery1.b_treated_as_rejection)
        assert ($r.recovery2.prior_replicated and $r.recovery2.changed_retry_denied)
        assert ($r.recovery2.fresh_quorum == $decided and not $r.outcomes.private_cut.public)
        assert ($r.outcomes.retry.stable and $r.outcomes.retry.exactly_once == $decided)
        assert ($r.outcomes.feed.ordered and $r.outcomes.feed.previous_preserved)
        assert ($r.outcomes.feed.entries == (if $decided {2} else {1}))
        let answer = $r.recovery2.answer
        if not $decided {
            assert ($answer.kind == 'Unknown' and $r.recovery2.reply_sha256 == null)
        } else if $r.shape == Seam {
            assert ($answer.kind == 'Match' and $answer.count == 7 and ($r.scan.packet_counts | math sum) == 0)
        } else {
            assert ($answer.kind == 'Miss' and $answer.count == 0)
        }
        if $r.layout == Resident and $r.cut != Assembly {
            assert ($r.resident.prior_frame_replicated_bytes == 200000 and $r.resident.issuer_target_bytes == 100000)
            assert ($r.resident.pins_released == (if $decided {2} else {1}))
        }
    }
    let work = $io.rows | group-by layout --to-table | sort-by layout | each {|g|
        let totals = ($g.items.0.work | columns) | each {|k|{name:$k total:($g.items.work | get $k | math sum)}} | transpose -ird
        {layout:$g.layout} | merge $totals
    }
    {counts:$io.counts work:$work comparisons:$io.comparisons controls:$io.controls.controls.name}
}

export def measure [data:path bin:path] {
    let profile = open --raw docs/research/ingress-plan.json | hash sha256
    let protocol = open --raw docs/research/ingress-protocol.md | hash sha256
    let extension = open --raw docs/research/ingress-advance.md | hash sha256
    let spec = open docs/research/ingress-plan.json
    let limit = (open ($data | path join prefix.json)).critical.bulk_limit_ns
    assert ($limit == $spec.bulk_limit_ns)
    let probe = $data | path join probe.out
    let check = replay $data verified-probe [($bin | path join ingress-probe) verify $probe]
    assert ($check.ok and $check.probe_sha256 == (open --raw $probe | hash sha256))
    assert ($check.rows == 128 and $check.plan_sha256 == $profile and $check.protocol_sha256 == $protocol)
    let rows = content $data probe | get rows | where not warmup
    let advanced = replay $data advance [($bin | path join prefix-audit) advance $data]
    assert ($advanced.plan_sha256 == $profile and $advanced.extension_sha256 == $extension)
    assert ($advanced.probe_sha256 == $check.probe_sha256 and not $advanced.qualification_evidence)
    {
        verified:$check cpu:(clock $rows $limit) early:(placement $data $advanced $rows)
        relief:(relief $data $rows)
        recovery:(physical $data $bin $profile $protocol)
    }
}
