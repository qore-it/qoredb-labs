use std assert

def counter [d:record field:string] {
    ($d.after_mixed | get $field) - ($d.before_mixed | get $field)
}

def audit [raw:record] {
    let verified = [1 2] | each {|id|
        let reads = $raw.audit | where member == $id
        assert (($reads | length) == 15 and $reads.0.domain_slot == 24 and $reads.14.domain_slot == 72)
        let snapshots = $reads.progress
        assert (($snapshots.target.store_id | uniq | length) == 1)
        assert ($snapshots.target.sequence == ($snapshots.target.sequence | sort))
        assert ($snapshots.audited_through == ($snapshots.audited_through | sort))
        assert ($reads.elapsed_ns == ($reads.elapsed_ns | sort))
        assert ($snapshots.14.target.sequence == $snapshots.14.audited_through)
        assert ($snapshots | all {|s|$s.failure == null and $s.target.sequence >= $s.audited_through})
        {peak:($snapshots.peak_lag | math max) verified:$snapshots.14.audited_through
            pages:$snapshots.14.pages service_ns:$snapshots.14.service_ns}
    }
    {peak:($verified.peak | math max) through:$verified.verified service:($verified.service_ns | math sum)}
}

def backs [raw:record] {
    mut prior = 0
    mut end = 0
    for step in $raw.transfers {
        let v = $step.window
        assert ($v.before == $prior and $v.through.slot > $prior and $v.through.slot <= $prior + 4)
        assert ($v.through.slot <= $step.target and $step.start_ns >= $end and $step.end_ns <= $raw.drained_ns)
        assert ($step.end_ns - $step.start_ns >= $v.elapsed_ns and $v.elapsed_ns >= $v.donor_ns + $v.install_ns)
        assert ($v.bytes > 0)
        $end = $step.end_ns
        $prior = $v.through.slot
    }
    let windows = $raw.transfers.window
    let overlap = $raw.offers | where {|x|
        $raw.transfers | any {|s|$s.start_ns < $x.ack_ns and $s.end_ns > $x.start_ns}
    } | length
    assert ($prior == 72 and $raw.copied == $prior and $raw.repair_bytes == ($windows.bytes | math sum))
    assert ($raw.overlapped_groups == $overlap)
    {bytes:$raw.repair_bytes overlap:$overlap windows:($windows | length) copied:$prior}
}

def policies [r:record] {
    let phases = [$r.policy.before $r.policy.shifted]
    let m = $phases | math sum
    for p in $phases {
        assert ($p.eligible == $p.attempted + $p.withheld and $p.eligible == $p.inferred + $p.rule_fallbacks)
        assert ($p.failed_labels == 0 and $p.useful <= $p.attempted and $p.avoided_waste <= $p.withheld)
    }
    assert ($r.policy.after_shift and $r.policy.rolled_back == ($r.arm == Learned))
    assert (($m.inferred > 0) == ($r.arm == Learned))
    assert (($m.eligible > 0) == ($r.arm != Native))
    if $r.arm == Learned {
        assert ($phases | all {|p|$p.inferred > 0})
        assert ($r.policy.shifted.rule_fallbacks > 0)
    } else {assert ($m.withheld == 0)}
    $m
}

export def bill [run:string report:record arm:record mixed:record oracle:record] {
    let r = $arm
    let resource = $r.resources
    let checks = $report.arms | where arm == $r.arm | get 0
    let c = $checks.mixed
    let visits = $r.published_reads | where through in 28..72
    assert (($visits | length) == 12 and ($mixed.offers | length) == 12)
    assert ($mixed.isolated_refused and $mixed.offers.accepted_bytes == $oracle.groups)
    mut previous = 0
    mut durations = []
    for event in ($mixed.offers | enumerate) {
        let i = $event.index
        let o = $event.item
        let v = $visits | get $i
        assert ($o.offer == $i and $o.due_ns == $i * 125000000 and $o.through == 28 + 4 * $i)
        assert ($o.through == $v.through and $v.through == $v.position and $o.read_ns == $v.read_ns)
        let clock = [$o.due_ns $o.sent_ns $o.start_ns $o.submit_ns $o.ack_ns $o.checked_ns]
        assert ($clock == ($clock | sort) and $o.start_ns >= $previous)
        assert ($o.through - $o.learner_at_ack == $o.copy_backlog)
        let close = $o.ack_ns - $o.start_ns
        let queue = $o.start_ns - $o.due_ns
        let other = $o.checked_ns - $o.ack_ns - $o.read_ns - $v.refresh_ns
        assert ($other >= 0 and $o.leader_ns.0 == 0 and $o.leader_ns.1 > 0 and $o.leader_ns.2 > 0)
        $durations = $durations | append {queue:$queue close:$close end_to_end:($queue + $close)
            refresh:$v.refresh_ns reads:$v.read_ns other:$other}
        $previous = $o.checked_ns
    }
    let timeline = $durations.end_to_end | sort
    let timely = $timeline | where $it <= 40000000 | length
    let wall = [$mixed.offers.11.ack_ns 1500000000] | math max
    let drain = [$wall $mixed.drained_ns] | math max
    let ok = $timely == 12 and $mixed.drained_ns <= 1500000000
    let payload = $oracle.groups | math sum
    let counters = $durations | math sum
    let serial = $counters.refresh + $counters.reads
    assert ($c.timely == $timely and $c.p50_ns == $timeline.5 and $c.p99_ns == $timeline.11)
    assert ($c.useful == $payload and $c.rate_bps == $payload * 1000000000 // $wall)
    assert ($c.drained_bps == $payload * 1000000000 // $drain and $c.screen == $ok)
    assert ($c.peak_backlog == ([$mixed.offers.copy_backlog 24] | flatten | math max))
    let ledger = audit $mixed
    let replica = backs $mixed
    let model = policies $r
    assert ($ledger.peak == $c.audit_peak and $replica.bytes == $c.copy_bytes and $model.inferred == $checks.inferences)
    if $arm.arm != Native {
        let root = $r.projection.0
        assert ($root.splits.0.snapshot == 24 and $root.splits.0.catch_up == 28 and not $root.splits.0.withdrawn)
        assert ($r.projection.1.splits.0.withdrawn and $r.projection.1.splits.0.snapshot == 73)
        assert ($r.projection.active.deliveries == [49 12 10] and $root.active.format == 2)
        assert ($r.checks == [changed_selector previous_generation cross_actor cross_branch pinned_resume old_policy withdrawn_branch])
    }
    {trial:$run arm:$arm.arm timely:$timely local_screen:$ok useful_bytes:$payload rate_bps:$c.rate_bps
        drained_bps:$c.drained_bps p50_ns:$timeline.5 p99_ns:$timeline.11 max_start_to_ack:($durations.close | math max)
        process_ns:$counters.close queue_ns:$counters.queue refresh_ns:$counters.refresh reads_ns:$counters.reads
        other_ns:$counters.other nonwrite_ns:$serial nonwrite_fits:($serial <= 1500000000) drain_ns:$mixed.drained_ns
        learner_lag:$c.peak_backlog overlapped:$replica.overlap transfer_bytes:$replica.bytes
        ledger_peak:$ledger.peak audit_service_ns:$ledger.service moves:$checks.moves packs:$checks.packs
        projection_frames:$checks.projection_bytes projection_allocation:$resource.projection.allocated
        backup_bytes:$r.backed_up io_read:(counter $resource read_bytes) io_write:(counter $resource write_bytes)
        process_ticks:((counter $resource user_ticks) + (counter $resource system_ticks))
        attempts:$model.attempted avoided_waste:$model.avoided_waste eligible:$model.eligible inferred:$model.inferred
        withheld:$model.withheld missed_savings:$model.missed_savings saved:$model.retained_savings
        inference_ns:$model.inference_ns measurement_ns:$model.measurement_ns}
}
