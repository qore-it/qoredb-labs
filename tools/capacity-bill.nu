use std assert

def pct [ns:list] {
    let ordered = $ns | sort
    [50 95 99] | each {|p|$ordered | get ((($ordered | length) * $p - 1) // 100)}
}

def lanes [r:record n:int width:int] {
    assert (($r.audits | length) == 2 * ($n + 3))
    let peaks = [1 2] | each {|id|
        let events = $r.audits | where member == $id
        let cuts = 0..$n | each {|i|$r.base + $i * $width}
        assert ($events.domain_slot == ($cuts ++ [$r.through $r.through]))
        let rows = $events.progress
        let end = $rows | get ($n + 2)
        for values in [$events.elapsed_ns $rows.audited_through $rows.service_ns $rows.target.sequence $rows.pages] {
            assert ($values == ($values | sort))
        }
        assert (($rows.target.store_id | uniq | length) == 1)
        assert ($rows | all {|p|$p.failure == null and $p.audited_through <= $p.target.sequence})
        assert ($end.target.sequence == $end.audited_through and not $end.in_flight and $end.pages > 0)
        {busy:$end.service_ns peak:$end.peak_lag}
    }
    {audit:($peaks.busy | math max) audit_peak:($peaks.peak | math max)}
}

def transfer [r:record horizon:int pack:bool width:int] {
    let windows = $r.transfers
    mut last = 0
    mut total = 0
    mut left = $r.through - $r.base + 24
    assert (($windows | length) * 4 == $left)
    for item in ($windows | enumerate) {
        let t = $item.item
        let w = $t.window
        let position = $r.base - 24 + 4 * $item.index
        let group = ($item.index - 6) // ($width // 4)
        let release = if $item.index < 6 {0} else {$r.offers | get $group | get ack}
        assert ($w.before == $position and $w.through.slot == $position + 4 and $w.through.policy == 0)
        let issued = if $item.index < 6 {$r.base} else {$r.base + ($group + 1) * $width}
        assert ($t.target == $issued and $w.bytes > 0)
        assert ($t.start_ns >= $release and $t.start_ns >= $last and $t.end_ns <= $r.drain)
        assert ($t.end_ns - $t.start_ns >= $w.elapsed_ns and $w.elapsed_ns >= $w.donor_ns + $w.install_ns)
        assert (($w.publication? != null) == $pack)
        if $pack {
            let p = $w.publication
            assert ($p.positions == 4 and $p.catalog_commits == 1 and $p.peak == 4 and $p.runs == 1)
            assert ($p.install_us * 1000 <= $w.install_ns)
        }
        $total += $t.end_ns - $t.start_ns
        if $t.end_ns <= $horizon {$left -= 4}
        $last = $t.end_ns
    }
    let overlap = $r.offers | where {|o|$windows | any {|t|$t.start_ns < $o.ack and $t.end_ns > $o.start}} | length
    {copy:$total install:($windows.window.install_ns | math sum) donor:($windows.window.donor_ns | math sum)
        copied_bytes:($windows.window.bytes | math sum) overlapped:$overlap end_debt:$left}
}

# Earliest schedule at the recorded durations, without scheduler gaps.
def replay [r:record horizon:int busy:int remove:string] {
    mut ready = 0
    mut serial = 0
    mut releases = [0 0 0 0 0 0]
    for x in $r.offers {
        let start = [$ready $x.due] | math max
        let ack = $start + (if $remove == writer {0} else {$x.ack - $x.start})
        if $ack > $x.due + 40000000 {return false}
        $releases = $releases | append $ack
        if $x.pair? != null {$releases = $releases | append $ack}
        $ready = $ack + $x.complete - $x.ack - (if $remove == reads {$x.work.total_ns} else {0})
        $serial += $ready - $start
    }
    mut done = 0
    mut parallel = 0
    if $remove != copy {
        for entry in ($releases | zip $r.transfers) {
            let elapsed = $entry.1.end_ns - $entry.1.start_ns
            $parallel += $elapsed
            $done = ([$done $entry.0] | math max) + $elapsed
        }
    }
    $ready <= $horizon and $done <= $horizon and ([$serial $parallel $busy] | math max) <= $horizon * 4 // 5
}

def voters [offers:list] {
    let times = [0 1 2] | each {|id|
        $offers | each {|o|
            let first = $o.foreground
            let last = $o.client
            let install = if $o.flush? == null or $id == 0 {{service_ns:0 wait_ns:0}} else {$o.flush.voters | get ($id - 1)}
            let early = if $o.pair?.early_flush? == null or $id == 0 {{service_ns:0 wait_ns:0}} else {$o.pair.early_flush.voters | get ($id - 1)}
            {service:(($first.service | get $id) + ($last.service | get $id) + $install.service_ns + $early.service_ns)
                accept:($first.accept | get $id) learn:($first.learn | get $id)
                wait:(($first.wait | get $id) + ($last.wait | get $id) + $install.wait_ns + $early.wait_ns)}
        } | math sum
    }
    assert ($times.0.service == 0 and $times.1.accept > 0 and $times.2.accept > 0)
    {voter:$times.service accept:$times.accept learn:$times.learn contention:$times.wait
        rpc_bytes:(($offers.client.bytes | math sum) + ($offers.foreground.bytes | math sum))
        ack_calls:($offers.foreground.calls | math sum) read_calls:($offers.client.calls | math sum)}
}

export def calculate [r:record] {
    let c = $r.case
    let group = $c.groups
    let arm = $c.arm? | default Native
    let pair = $arm in [Four Eight Log Span]
    let width = if $pair {8} else {4}
    let debt = if $arm == Four {4} else {$width}
    let tail = $arm in [Tail Both] or $pair
    let period = $c.period_us * 1000
    let horizon = $period * $group
    let quarter = $group // 4
    let rows = $r.offers
    assert ($r.isolated_refused and $r.base == 24 + 4 * $c.warm and $r.through == $r.base + $width * $group)
    assert (($rows | length) == $group and $rows.sent == ($rows.sent | sort) and $r.promote_ns > 0)
    let audits = lanes $r $group $width
    let transfer = transfer $r $horizon ($arm in [Pack Both] or $pair) $width
    let service = voters $rows
    mut previous = 0
    mut debt_cut = $r.base - 24
    mut durations = []
    for entry in ($rows | enumerate) {
        let i = $entry.index
        let o = $entry.item
        let through = $r.base + $width * ($i + 1)
        let times = [$o.due $o.sent $o.start $o.proposal $o.ack $o.complete $r.drain]
        assert ($o.id == $i and $o.bytes == 1888 * $width and $o.due == $i * $period and $o.start >= $previous)
        assert (($o.pair? != null) == $pair)
        assert ($times == ($times | sort) and $o.trace.through == $through)
        assert ($o.learner >= $debt_cut and $o.learner <= $through - $width and $o.learner mod 4 == 0)
        assert ($o.trace.positions == (($through - 3)..($through - 1) | each {|x|$x}) and $o.trace.subscriber_pages == 2)
        assert (($o.flush? != null) == $tail)
        let extra = if $tail {
            let f = $o.flush
            assert ($f.start >= $o.ack + $o.work.total_ns and $f.end <= $o.complete)
            assert ($f.voters.member == [1 2] and ($f.voters | all {|v|
                $v.debt == $debt and $v.through == $through and $v.commits == 1 and $v.service_ns + $v.wait_ns <= $f.end - $f.start
            }))
            $f.end - $f.start
        } else {0}
        assert (($o.work | reject total_ns | values | math sum) <= $o.work.total_ns)
        assert ($o.work.total_ns + $extra <= $o.complete - $o.ack)
        let queued = $rows | where {|j|$j.id > $i and $j.due <= $o.start} | length
        $durations = $durations | append {wait:($o.start - $o.due) ack:($o.ack - $o.due) decision:($o.ack - $o.proposal)
            service:($o.ack - $o.start) checked:($o.complete - $o.due) fg:($o.complete - $o.start)
            debt:($through - $o.learner) queue:$queued flush:$extra}
        $previous = $o.complete
        $debt_cut = $o.learner
    }
    let sum = $durations | math sum
    let timely = $durations | where ack <= 40000000 | length
    let bytes = $rows.bytes | math sum
    let acked = $rows.ack | math max
    let busy = ([$sum.fg $transfer.copy $audits.audit] | math max) * 5 <= 4 * $horizon
    let fit = $timely == $group and $r.drain <= $horizon
    let bill = {payload:$bytes offered_bps:($bytes * 1000000000 // $horizon)
        ack_bps:($bytes * 1000000000 // ([$horizon $acked] | math max))
        served_bps:($bytes * 1000000000 // ([$horizon $r.drain] | math max))
        ack_ns:(pct $durations.ack) service_ns:(pct $durations.service) checked_ns:(pct $durations.checked)
        first_wait_ns:(($durations.wait | first $quarter | math sum) // $quarter)
        last_wait_ns:(($durations.wait | last $quarter | math sum) // $quarter)
        max_wait_ns:($durations.wait | math max) peak_waiting:($durations.queue | math max)
        timely:$timely foreground:$sum.fg writer:$sum.service decision:$sum.decision
        read:($rows.work.total_ns | math sum) history:($rows.work.history_ns | math sum)
        stream:($rows.work.stream_ns | math sum) oracle:($rows.work.oracle_ns | math sum)
        peak_debt:([24 ($durations.debt | math max)] | math max)
        horizon:$horizon drain:$r.drain deadline_fit:$fit reserved:($fit and $busy) busy_fit:$busy
        free_writer:(replay $r $horizon $audits.audit writer)
        free_reads:(replay $r $horizon $audits.audit reads)
        free_copy:(replay $r $horizon $audits.audit copy)} | merge $audits | merge $transfer | merge $service
    let on_time = $rows | where complete <= $horizon | length
    let decided = $rows | where ack <= $horizon | length
    let partial = $r.transfers | where end_ns <= $horizon | length
    let first = if $arm == Four {4 * ($rows | where {|o|$o.pair.first_ack <= $horizon and $o.ack > $horizon} | length)} else {0}
    let back = 24 + $width * $decided + $first - 4 * $partial
    assert ($back >= 0 and $back + $width * ($group - $decided) - $first == $bill.end_debt)
    {bill:$bill flush_ns:$sum.flush acked_at_horizon:$decided checked_at_horizon:$on_time learned_debt:$back
        intrinsically_late:($durations.service | where $it > 40000000 | length)
        peak_send_delay:($rows | each {|o|$o.sent - $o.due} | math max)
        point_ns:($rows.work.point_ns | math sum) rank_ns:($rows.work.ranked_ns | math sum)
        effective_ns:($rows.work.effective_ns | math sum)
        history_pages:($rows | each {|o|$o.trace.pages.3 + (if $pair {$o.pair.intermediate.pages.3} else {0})} | math sum)
        no_gaps:(replay $r $horizon $audits.audit none)}
}
