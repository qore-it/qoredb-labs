#!/usr/bin/env nu
# Row arithmetic for the Select 024 price grid: the depth-six prior rows and
# the 48-case deployments that add the temporal directory.
use edge-prices.nu [shift-stats star-list frame bill check price charge case-limit edge-query calendars]
use select-prices-model.nu *

export def bulks-of [mix: record] {
    let rows = ($mix.primary.timing.rows | where {|r| ($r.id mod 4) == 2 } | sort-by id)
    if ($rows | length) != 48 { fail "State calendar count" }
    if (($rows | get id) != (0..47 | each {|i| 4 * $i + 2 })) { fail "State IDs" }
    if (($rows | get case.arm | uniq) != ["State"]) { fail "State arm" }
    let bulk = ($rows | get case.bulk)
    if ($bulk | any {|x| $x not-in [1 5 9] }) { fail "bulk outside the calendar" }
    $bulk
}
export def grids-of [mix: record, bulk: list] {
    let two = (calendars $mix 2)
    let ten = (calendars $mix 10)
    {
        "2": (0..47 | each {|i| {calendar: ($two | get $i), bulk: ($bulk | get $i)} })
        "10": (0..47 | each {|i| {calendar: ($ten | get $i), bulk: ($bulk | get $i)} })
    }
}
# The frozen prior charge is the Shift Log star at 100% useful bulk.
export def prior-star [stats: record] {
    let stars = (star-list $stats)
    let hit = ($stars | where {|x| $x.layout == "Log" and $x.detach == false and $x.raw == 1_000_000 })
    if ($hit | length) != 1 { fail "prior star" }
    ($hit | first).star
}
export def prior-row [grid: list, star: record, p: record, pb: int, slow: int,
    replace: bool, churn: bool] {
    mut masks = [0 0 0 0 0 0 0]
    mut groups = []
    mut limits = []
    mut bills = []
    for i in 0..47 {
        let case = (deploy ($grid | get $i) $p $star $pb $slow $replace $churn)
        if ($i mod 16) == 0 { $groups = ($groups | append $case.adjusted) }
        if $case.adjusted != ($groups | get ($i // 16)) { fail "wrong price group" }
        let limit = (limit-of $case $p)
        for j in 0..4 {
            let ppm = ($PRIOR_POINTS | get $j)
            if $limit != null and $limit >= $ppm {
                $masks = ($masks | update $j {|m| $m | bits or (1 | bits shl $i) })
            }
        }
        if (price (case-view $case) (charge $p $ONE true false)).fits {
            $masks = ($masks | update 5 {|m| $m | bits or (1 | bits shl $i) })
        }
        if (price (case-view $case) (charge $p $ONE false true)).fits {
            $masks = ($masks | update 6 {|m| $m | bits or (1 | bits shl $i) })
        }
        $limits = ($limits ++ [$limit])
        $bills = ($bills | append $case)
    }
    let last = ($bills | last)
    let reach = (cd ($pb * 1_000_000_000_000_000) 900_000)
    let all = (if ($limits | any {|x| $x == null }) { null } else { $limits | math min })
    {
        layout: "Log", detach: false, kind: "Bundle", placement: "One-4608"
        pb: $pb, slow: $slow, scenario: "Raw", replace: $replace, churn: $churn
        pack: $p, groups: $groups, limits: $limits, all_limit: $all
        masks: $masks, pass: ($masks | each {|m| popcount $m })
        case190_hit: (price (case-view $last) $p.read_increment)
        case190_miss: (price (case-view $last) (charge $p $ONE false false))
        resident_bytes: ($reach * ($p.tickets + 576))
        temporary_bytes: (2 * ($p.allocated + (if $p.tickets == 0 { 576 } else { 0 })))
        bills_sha256: ($bills | to json -r | hash sha256)
    }
}
# Root and staging descriptors printed beside each canopy row.
export def canopy-meta [p: record, pb: int, depth: int, all: any] {
    let count = (1 | bits shl $depth)
    let stars = (cd ($pb * 10_000_000_000) 9)
    let roots = (cd $stars $count)
    let fill = ([9 5 1] | each {|m|
        let seconds = (cd (9 * $count) (100 * $m))
        let slow = (cd (9000 * $count) (100 * $m))
        {bulk: $m, run_seconds: $seconds, slow_seconds: $slow
            day: ($seconds <= 86400), slow_day: ($slow <= 86400)}
    })
    {
        depth: $depth, bytes: (4516 + 32 * $depth), width: $p.data_width
        stars: $stars, roots: $roots, root_bytes: (64 * $roots)
        minimum_hot: (if $all == null { null } else { 64 * (scale-ceil $stars ($ONE - $all) ($ONE * $count)) })
        capacity: $count, fill: $fill, staging_per_copy: ($count * 900_000)
        unsealed_bytes: ($count * 25 * $p.data_width), slot_slack: ($p.data_width - (4516 + 32 * $depth))
    }
}
export def select-row [grid: list, star: record, p: record, files: record, shape: string,
    layout: string, entire: bool, pb: int, slow: int, replace: bool, churn: bool] {
    let d = (directory $p $files $layout $entire $pb)
    let has_index = ($layout != "Formula")
    let aux = (edge-query $p.locator_width)
    let data_page = (edge-query $p.data_width)
    let surcharges = [
        (if $has_index { $aux } else { 0 })
        (if $has_index { 2 * $aux } else { $aux })
        $data_page
        $aux
    ]
    mut fixed = [0 0 0 0 0 0]
    mut extra = [0 0 0 0]
    mut partial = [0 0 0 0 0]
    mut adverse = [0 0 0 0 0]
    mut caps = []
    mut bills = []
    for i in 0..47 {
        let case = (quote ($grid | get $i) $d $p $star $pb $slow $replace $churn)
        let limit = (limit-of $case $p)
        $caps = ($caps ++ [$limit])
        for j in 0..5 {
            let ppm = ($POINTS | get $j)
            if $limit != null and $limit >= $ppm {
                $fixed = ($fixed | update $j {|m| $m | bits or (1 | bits shl $i) })
            }
        }
        for j in 0..3 {
            if (probe $case $p ($surcharges | get $j)) {
                $extra = ($extra | update $j {|m| $m | bits or (1 | bits shl $i) })
            }
        }
        for j in 0..4 {
            if $limit != null {
                let cache = ($d.miss_ppm | get $j)
                if $cache != null and $cache <= $limit {
                    $partial = ($partial | update $j {|m| $m | bits or (1 | bits shl $i) })
                }
                let worst = ($d.adversarial | get $j)
                if $worst != null and $worst <= $limit {
                    $adverse = ($adverse | update $j {|m| $m | bits or (1 | bits shl $i) })
                }
            }
        }
        $bills = ($bills | append $case)
    }
    let cap = (if ($caps | any {|x| $x == null }) { null } else { $caps | math min })
    let last = ($bills | last)
    {
        shape: $shape, layout: $layout, pb: $pb, slow: $slow, replace: $replace
        churn: $churn, allocation: $p.unit, whole_entry: $entire
        directory: $d, ceilings: $caps, all_limit: $cap
        minimum: (if $cap == null { null } else { dir-minimum $d $files $cap })
        fixed: $fixed, extra: $extra, cache: $partial, adversarial: $adverse
        pass: ($fixed | each {|m| popcount $m })
        under_cap: ($partial | each {|m| popcount $m })
        stress: ($extra | each {|m| popcount $m })
        billing_sha256: ($bills | to json -r | hash sha256)
        case190: (price (case-view $last) $p.read_increment)
        miss190: (price (case-view $last) (charge $p $ONE false false))
    }
}
