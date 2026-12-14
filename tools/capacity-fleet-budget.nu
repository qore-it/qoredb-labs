# Rate budgets use exact demanded bytes, not rounded positions/s.
def divup [x:int d:int] { ($x // $d) + (if ($x mod $d) == 0 {0} else {1}) }

export def compute-hint [m:record plan:record] {
    let unit = $plan.new_bytes_per_version * $plan.versions_per_write
    let growth = $plan.growth_bps
    let usable = 100 - $plan.reserve_pct
    let ns = 10000000 * $usable
    let budget = $ns * $m.bytes_per_group // $growth
    let small = $ns * 1000 * $m.positions // $growth
    {
        bytes_per_position:$unit
        positions_1888_s:(divup $growth $unit)
        positions_1000_s:(divup $growth 1000)
        groups_s_required:(divup $growth $m.bytes_per_group)
        lane_budget_ns_1888:($ns * $unit // $growth)
        lane_budget_ns_1000:($ns * 1000 // $growth)
        group_budget_ns:$budget
        spacing_min_ns:(divup ($m.fg_min_ns * 100) $usable)
        spacing_max_ns:(divup ($m.fg_max_ns * 100) $usable)
        lanes_fg_1888:(divup $m.fg_max_ns $budget)
        lanes_fg_1000:(divup $m.fg_max_ns $small)
        lanes_voter_1888:(divup $m.voter_max_ns $budget)
        lanes_voter_1000:(divup $m.voter_max_ns $small)
        best_lanes_fg_1888:(divup $m.fg_min_ns $budget)
        best_lanes_voter_1888:(divup $m.voter_min_ns $budget)
        one_worker_groups_s:($ns // $m.fg_max_ns)
        partitioned:false
        note:'Equivalent independent service lanes at unchanged occupancy, not a demonstrated partition.'
    }
}

export def requests [ctx:record p:record write:int protected:int links:record] {
    let month = 2592000
    let interval = $ctx.repair_days * 86400
    let ops = [1000000 450000000000] | each {|size|
        let class_a = 2 * (divup ($write * $month) $size)
        let point = divup ($ctx.read_bps * $month) 4096
        let audit = divup $protected $size
        let repair_read = divup ($links.donor_total * $interval) $size
        let repair_write = divup ($links.repair * $interval) $size
        let b = $point + $audit
        let operations_a = divup ($class_a * $p.class_a_micro) 1000
        let operations_b = divup ($b * $p.class_b_micro) 1000
        let a_per_s = divup ($class_a + (divup ($repair_write * $month) $interval)) $month
        let b_per_s = divup ($b + (divup ($repair_read * $month) $interval)) $month
        let a_buckets = divup (100 * $a_per_s) ((100 - $ctx.reserve_pct) * $p.writes_per_s_bucket)
        let b_buckets = divup (100 * $b_per_s) ((100 - $ctx.reserve_pct) * $p.reads_per_s_bucket)
        {object_bytes:$size class_a:$class_a point:$point audit:$audit class_b:$b
            repair_get:$repair_read repair_put:$repair_write
            class_a_usd_micro:$operations_a class_b_usd_micro:$operations_b
            repair_usd_micro:(divup ($repair_read * $p.class_b_micro + $repair_write * $p.class_a_micro) 1000)
            peak_a_s:$a_per_s peak_b_s:$b_per_s initial_bucket_equivalents:([$a_buckets $b_buckets] | math max)}
    }
    {reads_s_4k:(divup $ctx.read_bps 4096) objects:$ops
        class_b_ops_month:$ops.0.class_b class_b_usd_micro_month:$ops.0.class_b_usd_micro
        class_a_usd_micro_month_1m:$ops.0.class_a_usd_micro
        class_a_usd_micro_month_450g:$ops.1.class_a_usd_micro}
}
