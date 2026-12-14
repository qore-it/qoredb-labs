#!/usr/bin/env nu
# Integer model shared by the independent Select 024 price verifier.
# Star, calendar bill and limit arithmetic come from edge-prices.nu.
use edge-prices.nu [frame bill check price charge case-limit edge-query]

export const ONE = 1_000_000
export const DAY = 86_400
export const PER_RUN = 576
export const QUERY = 200_000_000
# Integer millionth miss thresholds and resident GB points of the plan.
export const POINTS = [0 10_000 50_000 100_000 250_000 1_000_000]
# The earlier Edge cold-miss grid, still used by the prior charge itself.
export const PRIOR_POINTS = [0 100_000 250_000 500_000 1_000_000]
export const MEMORY = [8 32 128 512 2_048]
export const SHAPES = ["Clock" "Shuffle" "Reverse" "Corrections" "Ties" "Gaps"]
export const LAYOUTS = ["Flat" "Log" "Switch" "Formula"]

export def fail [msg: string] { error make {msg: $"select-prices: ($msg)"} }
export def cd [a: int, b: int] { ($a // $b) + (if ($a mod $b) == 0 { 0 } else { 1 }) }
export def nm [a: int, u: int] { ((($a + $u - 1) // $u) * $u) }
export def ilog2 [n: int] {
    mut k = 0
    mut v = $n
    while $v > 1 { $v = ($v // 2); $k = $k + 1 }
    $k
}
export def popcount [m: int] {
    mut x = $m
    mut n = 0
    while $x != 0 { $n = ($n + ($x | bits and 1)); $x = ($x | bits shr 1) }
    $n
}
# ceil(a*b/d) without forming a*b, which exceeds i64 for canopy roots.
export def scale-ceil [a: int, b: int, d: int] {
    let q = ($a // $d)
    let r = ($a mod $d)
    ($q * $b) + (cd ($r * $b) $d)
}
# The depth-six 5,120 B slot: 4,516 B body plus 32 B per depth; 64 children.
export def canopy-pack [unit: int] {
    let width = (nm 4708 $unit)
    let locator = (nm 4160 $unit)
    let records = 25
    let allocated = ($records * $width)
    let units = ((cd ($allocated * 4096) 4160) + 576 + 1)
    {
        unit: $unit, isolated: false, data_width: $width, locator_width: $locator
        data_records: $records, locator_records: 0, allocated: $allocated, units: $units
        tickets: 0, metadata_bytes: 512, locator_accesses: 8, max_accesses: 1
        memory_bps: 6_250_000, read_increment: ((edge-query $width) - 457_812_500)
    }
}
# The prior material has no auxiliary tickets, so the fused 576 B is charged.
export def adjust [p: record, replace: bool, churn: bool, bulk: int, old: list] {
    let credit = if $replace { 100_000 } else { 0 }
    let body = (($old | get (if $replace { 1 } else { 0 }))
        + (cd ($bulk * ($p.units - $credit)) 9))
    let hz = ($bulk * 100)
    let div = if $churn { 1 } else { 9 }
    let fused = if $p.tickets == 0 { 576 } else { 0 }
    {
        bulk: $bulk, body: $body
        verification: (cd ($hz * (900_000 + $p.tickets + $fused)) $div)
        temporary_write_per_owner: (cd ($hz * ($p.allocated + $fused)) $div)
    }
}
# Greedy whole-page cache with the most keys per packet first.
def miss [occ: list, runs: int, remaining: int] {
    if ($occ | is-empty) { return 0 }
    mut pages = ($remaining // 4096)
    mut hits = 0
    for n in ($occ | sort -r) {
        let used = ([$runs $pages] | math min)
        $hits = ($hits + $used * $n)
        $pages = ($pages - $used)
    }
    let total = ($runs * 16)
    (cd (($total - $hits) * $ONE) $total)
}
def resident-miss [occ: list, runs: int, gb: int, fence: int] {
    let rem = ($gb * 1000 * $ONE - $fence)
    if $rem < 0 { null } else { miss $occ $runs $rem }
}
export def directory [p: record, files: record, layout: string, entire: bool, pb: int] {
    let runs = (cd ($pb * 10_000_000_000) $PER_RUN)
    let levels = ((ilog2 ($runs - 1)) + 2)
    let seal = ($files.anchor + 64)
    let route = $files.index
    let aux = ($files.auxiliary_pages * $p.locator_width)
    let fence = ($seal * $runs)
    let lookup = (16 * $levels + 128 + 32 + 352
        + (if $layout == "Formula" { 0 } else {
            16 + (if $entire { ($files.sizes | math max) }
                else if $layout == "Flat" { 32 + 6 * 48 }
                else { 32 + 16 * (1 + (ilog2 $files.longest)) })
        }))
    let misses = (do {
        mut list = []
        for gb in $MEMORY { $list = ($list ++ [(resident-miss $files.occupancy $runs $gb $fence)]) }
        $list
    })
    {
        runs: $runs, seal_bytes: $seal, route_bytes: $route, aux_bytes: $aux
        full_resident: ($fence + $route * $runs), fence_resident: $fence
        lookup: $lookup, query_memory: (cd ($QUERY * $lookup) 4096)
        policy_refresh: (cd (128 * $runs) (30 * $DAY))
        miss_ppm: $misses
        adversarial: (do {
            mut list = []
            for m in $misses { $list = ($list ++ [(if $m == null { null } else if $m == 0 { 0 } else { $ONE })]) }
            $list
        })
    }
}
export def dir-minimum [d: record, files: record, ppm: int] {
    if ($files.occupancy | is-empty) { return $d.fence_resident }
    mut lo = 0
    mut hi = (($d.route_bytes * $d.runs) // 4096)
    while $lo < $hi {
        let mid = (($lo + $hi) // 2)
        if (miss $files.occupancy $d.runs ($mid * 4096)) <= $ppm { $hi = $mid } else { $lo = ($mid + 1) }
    }
    ($d.fence_resident + $lo * 4096)
}
# The record half of edge-prices' Case view, used by price/charge/limit.
export def case-view [c: record] {
    {
        oracle: $c.oracle, memory: $c.memory, verification: $c.adjusted.verification
        temporary: $c.adjusted.temporary_write_per_owner, pb: $c.pb
    }
}
export def limit-of [c: record, p: record] { case-limit (case-view $c) $p }
export def probe [c: record, p: record, inc: int] {
    (price (case-view $c) ($p.read_increment + $inc)).fits
}
# One printed case: the directory surcharge is added to the retained body.
export def quote [input: record, d: record, p: record, star: record, pb: int,
    slow: int, replace: bool, churn: bool] {
    let prior = (frame $star 1_000_000 $input.bulk)
    let adjust0 = (adjust $p $replace $churn $input.bulk $prior.bodies)
    let extra = (($d.seal_bytes - 64) + (cd ($d.aux_bytes * 4096) 4160))
    let body = ($adjust0.body + (cd ($input.bulk * $extra) $PER_RUN))
    let change = ($adjust0 | update body $body)
    let cold = (bill $input.calendar $slow $body)
    let base = (check $cold $prior $pb $slow true)
    let hz = ($input.bulk * 100)
    let add = (32 * $hz)
    let den = if $churn { 1 } else { $PER_RUN }
    let build = (cd ($hz * ($d.seal_bytes - 64 + $d.aux_bytes)) $den)
    let replay = (cd ($hz * 20480) $den)
    let repair = (cd $add 7)
    let audit = (cd $add 30)
    let half = (cd $repair 2)
    let link0 = (($base.link | get 0) + $half)
    let ingress = ($base.ingress + $repair)
    let oracle = ($base
        | update stored ($base.stored + 4 * $add * $DAY)
        | update read ($base.read + 3 * $add + $repair + 4 * $audit + $add + $d.policy_refresh + $replay)
        | update write ($base.write + 2 * $add + $repair + 2 * ($d.policy_refresh + $build))
        | update source ($base.source + 2 * $add + $half + $audit + $d.policy_refresh + $replay)
        | update target ($base.target + $add + $repair + $d.policy_refresh + $build)
        | update link [$link0 ($base.link | get 1)]
        | update ingress $ingress
        | update restore ($base.restore + $repair)
        | update fits ($base.fits and ($link0 <= $pb * 800 * $ONE) and ($ingress <= $pb * 1800 * $ONE)))
    {
        adjusted: {
            bulk: $change.bulk, body: $change.body, verification: $change.verification
            temporary_write_per_owner: $change.temporary_write_per_owner
        }
        oracle: $oracle, memory: ($p.memory_bps + $d.query_memory), pb: $pb
    }
}
# A prior deployment without the temporal directory: the canopy row itself.
export def deploy [input: record, p: record, star: record, pb: int, slow: int,
    replace: bool, churn: bool] {
    let prior = (frame $star 1_000_000 $input.bulk)
    let change = (adjust $p $replace $churn $input.bulk $prior.bodies)
    let cold = (bill $input.calendar $slow $change.body)
    {
        adjusted: {
            bulk: $change.bulk, body: $change.body, verification: $change.verification
            temporary_write_per_owner: $change.temporary_write_per_owner
        }
        oracle: (check $cold $prior $pb $slow true), memory: $p.memory_bps, pb: $pb
    }
}
