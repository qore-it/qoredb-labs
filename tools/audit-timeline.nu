const CLASSES = ["write" "point_latest" "range_page" "feed_page"]

def require [condition: bool, reason: string] {
    if not $condition { error make {msg: $reason} }
}

def percentile99 [values: list<int>] {
    let sorted = ($values | sort)
    require (not ($sorted | is-empty)) "no latency samples"
    let index = (((($sorted | length) - 1) * 0.99) | math round | into int)
    $sorted | get $index
}

def load-rows [cell: record, cadence_ns: int] {
    let rows = (open --raw $cell.evidence.path | lines | each {|line| $line | from json})
    let n = ($rows | length)
    require ($cell.evidence.enabled and not $cell.evidence.capped and $cell.evidence.error == null and $cell.evidence.lines == $n and $cell.offered_ops == $n and $cell.completed_ops == $n) $"operation counts differ in ($cell.cell)"
    $rows | enumerate | each {|entry|
        let row = $entry.item
        let index = $entry.index
        let offer = $row.offered_ns
        let start = $row.product_start_ns
        let end = $row.product_end_ns
        let acquire = ($row | get -o write.writer_acquire_ns)
        let durable = ($row | get -o write.durable_commit_ns)
        require ($row.cell == $cell.cell and $row.repeat == $cell.repeat and $row.op == ($CLASSES | get ($index mod 4)) and $row.cycle == ($index // 4) and $row.outcome == "ok") $"wrong offer order or outcome in ($cell.cell)"
        require ($offer == $index * $cadence_ns and $start >= $offer and $end >= $start and $row.completion_ns == $end - $offer and $row.queue_ns == $start - $offer and $row.product_ns == $end - $start and $row.audit_sample_ns >= $end) $"invalid operation clocks in ($cell.cell)"
        if $index > 0 {
            let prev = ($rows | get ($index - 1))
            require ($prev.product_end_ns <= $start) $"overlapping foreground calls in ($cell.cell)"
        }
        if $row.op == "write" {
            require ($row.write.timing_present and $acquire != null and $durable != null and $acquire >= 0 and $durable >= 0 and $acquire + $durable <= $row.product_ns and $row.write.ack_ns == $end) $"write timing or ACK does not reconcile in ($cell.cell)"
        } else {
            require ($row.write == null) $"write timing attached to a read in ($cell.cell)"
        }
        $row | merge {offer_ns: $offer, start_ns: $start, end_ns: $end, acquire_ns: $acquire, durable_ns: $durable}
    }
}

def check-age [cell: record, rows: table, seed: int] {
    let acks = ($rows | where op == write | get write)
    require ($acks | enumerate | all {|w| $w.item.sequence == ($seed + $w.index + 1)}) $"wrong ACK sequence in ($cell.cell)"
    let sampling = $cell.client.telemetry.audit_sampling
    let end = $cell.audit.debt_age
    let initial = $sampling.initial_frontier
    let first = {at: $sampling.first_sample_ns, target: $initial.target, through: $initial.audited_through}
    let middle = ($rows | each {|row|
        require ($row.audit.target == $seed + $row.cycle + 1) $"wrong per-offer audit target in ($cell.cell)"
        {at: $row.audit_sample_ns, target: $row.audit.target, through: $row.audit.audited_through}
    })
    let final = {at: $end.window_end_ns, target: $cell.audit.target_head, through: $cell.audit.audited_through}
    let samples = ([$first] | append $middle | append $final)
    require ($first.target == $seed and $end.window_end_ns == $cell.window.wall_ns and ($samples | length) == $end.samples) $"invalid audit boundaries in ($cell.cell)"
    let ages = ($samples | enumerate | each {|sample|
        let item = $sample.item
        require ($item.target >= $item.through) $"audit ahead of target in ($cell.cell)"
        let gap = if $sample.index == 0 { 0 } else {
            let prev = ($samples | get ($sample.index - 1))
            require ($item.at >= $prev.at and $item.through >= $prev.through and $item.target >= $prev.target) $"nonmonotonic audit snapshots in ($cell.cell)"
            $item.at - $prev.at
        }
        if $item.target == $item.through {
            {oldest: null, age: null, gap: $gap}
        } else {
            let oldest = $item.through + 1
            let origin = if $oldest <= $seed { 0 } else { ($acks | get ($oldest - $seed - 1)).ack_ns }
            require ($item.at >= $origin) $"audit age precedes an ACK in ($cell.cell)"
            {oldest: $oldest, age: ($item.at - $origin), gap: $gap}
        }
    })
    let last = ($ages | get (($ages | length) - 1))
    let peak = ($ages.age | compact | append 0 | math max)
    let gap = ($ages.gap | math max)
    require ($last.oldest == $end.oldest_unverified_sequence and $last.age == $end.oldest_unverified_age_ns and $peak == $end.peak_sampled_oldest_ns and $gap == $end.max_sample_gap_ns) $"age or sample gap differs in ($cell.cell)"
    {peak_oldest_ns: $peak, max_gap_ns: $gap, debt: ($final.target - $final.through), final_age_ns: $last.age, n_samples: ($ages | length)}
}

def tail-sample [rows: table, sample: record] {
    let wait = $sample.start_ns - $sample.offer_ns
    let service = $sample.end_ns - $sample.start_ns
    let prior = ($rows | where {|row| $row.start_ns < $sample.start_ns and $row.end_ns > $sample.offer_ns and $row.end_ns <= $sample.start_ns} | each {|row|
        let left = ([$sample.offer_ns $row.start_ns] | math max)
        let right = ([$sample.start_ns $row.end_ns] | math min)
        let overlap = ([($right - $left) 0] | math max)
        let non_durable = $row.end_ns - $row.start_ns - ($row.durable_ns | default 0)
        {overlap_ns: $overlap, durable_overlap_min_ns: ([($overlap - $non_durable) 0] | math max)}
    })
    let active = ($prior.overlap_ns? | default [] | append 0 | math sum)
    let lower = ($prior.durable_overlap_min_ns? | default [] | append 0 | math sum)
    {
        cycle: $sample.cycle,
        op: $sample.op,
        completion_ns: ($sample.end_ns - $sample.offer_ns),
        queue_and_prepare_ns: $wait,
        product_ns: $service,
        own_durable_ns: $sample.durable_ns,
        earlier_calls_during_wait_ns: $active,
        earlier_durable_overlap_min_ns: $lower,
        outside_product_calls_during_wait_ns: ($wait - $active),
    }
}

def reconcile [cell: record, config: record] {
    let head = $config.initial_transactions + $config.offered_cycles
    require ($cell.oracle_ok and $cell.bounded and $cell.error_count == 0 and $cell.committed == $config.offered_cycles and $cell.final_head == $head and $cell.audit.target_head == $head and $cell.input_digest == $config.input_digest and $cell.oracle.observed_digest == $config.input_digest and $cell.audit_post_stop.credited == false and $cell.root_removed) $"invalid workload, head or oracle in ($cell.cell)"
    let rows = (load-rows $cell ($config.paced_interval_us * 1_000))
    let age = (check-age $cell $rows $config.initial_transactions)
    let n = ($rows | length)
    require ($n == $config.offered_cycles * 4 and (percentile99 $rows.completion_ns) == $cell.p99_ns) $"operation geometry or overall p99 differs in ($cell.cell)"
    let per_op = ($rows | group-by op | transpose op rows | each {|group|
        let reported = ($cell.client.telemetry.classes | get $group.op)
        let queue = ($group.rows | get queue_ns)
        let service = ($group.rows | get product_ns)
        let p99 = (percentile99 $group.rows.completion_ns)
        let count = ($group.rows | length)
        require ($reported.completed == $count and $reported.completion_p99_ns == $p99) $"per-class p99 differs in ($cell.cell)"
        {op: $group.op, count: $count, p99_completion_ns: $p99, p99_service_ns: (percentile99 $service), p99_queue_ns: (percentile99 $queue)}
    })
    let p99_row = ($rows | sort-by completion_ns | get ((($n - 1) * 0.99) | math round | into int))
    let worst = ($rows | sort-by --reverse completion_ns | get 0)
    let writes = ($rows | where op == write)
    {
        repeat: $cell.repeat,
        cell: $cell.cell,
        p99_ns: $cell.p99_ns,
        per_op: $per_op,
        durable_ns: {p99: (percentile99 $writes.durable_ns), max: ($writes.durable_ns | math max), total: ($writes.durable_ns | math sum)},
        writer_acquire_ns: {p99: (percentile99 $writes.acquire_ns), max: ($writes.acquire_ns | math max)},
        p99_path: (tail-sample $rows $p99_row),
        worst_path: (tail-sample $rows $worst),
        age: $age,
        ops: $n,
        audit_peak_count: $cell.audit.peak_lag,
        credited_after_stop: $cell.audit_post_stop.advanced_past_measurement,
    }
}

def main [report: path] {
    let study = (open $report)
    let config = $study.config
    require ($study.schema == "qoredb-audit-study/v1" and $study.claim == "none" and $study.ok and $config.ops_per_cycle == 4 and $config.repeats > 0 and ($study.cells | length) == $config.repeats * 4) "expected a complete instrumented audit study"
    $study.cells | each {|cell| reconcile $cell $config} | to json
}
