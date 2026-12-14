#!/usr/bin/env nu
# Integer-only independent price verifier, keyed by State ID 4i+2.
const BASE = 100_000
const DAY = 86_400
const WEEK = 604_800
const NODE = 64
const HEADER_SHIFT = 120
const ONE = 1_000_000
const QUERY = 200_000_000
const OLD = 457_812_500
const PPM = [0 100_000 250_000 500_000 1_000_000]
const SLOTS = [4160 4_608 5_120 6_144 8_192]
def cd [a:int b:int] { ($a // $b) + (if ($a mod $b) == 0 {0} else {1}) }
def nm [a:int u:int] { ((($a + $u - 1) // $u) * $u) }
def popcount [m:int] {
    mut x = $m
    mut n = 0
    while $x != 0 { $n = ($n + ($x | bits and 1)); $x = ($x | bits shr 1) }
    $n
}
def fail [msg:string] { error make {msg: $"edge-prices: ($msg)"} }
def leaves [page:int] { (cd $BASE $page) }
def window-walk [lo:int hi:int page:int ws:int we:int] {
    let start = ($lo * $page)
    let end = ([($hi * $page) $BASE] | math min)
    if $end <= $ws or $we <= $start { return {leaves:0 bytes:0 summaries:1} }
    if ($hi - $lo) == 1 { return {leaves:1 bytes:($end - $start) summaries:0} }
    let half = (($hi - $lo) // 2)
    let a = (window-walk $lo ($lo + $half) $page $ws $we)
    let b = (window-walk ($lo + $half) $hi $page $ws $we)
    {leaves:($a.leaves + $b.leaves) bytes:($a.bytes + $b.bytes) summaries:($a.summaries + $b.summaries)}
}
def window-evidence [page:int ws:int we:int] {
    let w = (window-walk 0 (leaves $page) $page $ws $we)
    48 * $w.summaries + 4 * $w.leaves
}
# Shift frontier walk for the documented 1 B insert and 1 B drop.
def shift-walk [lo:int hi:int page:int] {
    let start = ($lo * $page)
    let end = ([($hi * $page) $BASE] | math min)
    let interior = (([1 99_999 100_000] | any {|c| $start < $c and $c < $end}))
    let removed_whole = (99_999 <= $start and $end <= 100_000)
    let overlaps = ($start < 100_000 and 99_999 < $end)
    let insertion_inside = ($start < 1 and 1 < $end)
    let kept_whole = ((not $overlaps) and (not $insertion_inside))
    let kept = (if $kept_whole {1} else {0})
    let dropped = (if $removed_whole {1} else {0})
    if (not $interior) and ($removed_whole or $kept_whole) {
        return {kept:$kept dropped:$dropped
            kept_bytes:(if $kept_whole {$end - $start} else {0})
            opened:0 opened_bytes:0
            removed:(if $removed_whole {$end - $start} else {0})
            fragments:0 fragment_bytes:0}
    }
    if ($hi - $lo) == 1 {
        let points = (([$start $end] | append ([1 99_999 100_000] | where {|c| $start <= $c and $c <= $end})) | uniq | sort)
        mut frags = 0
        mut fbytes = 0
        mut removed = 0
        for p in 0..((($points | length) - 2)) {
            let l = ($points | get $p)
            let r = ($points | get ($p + 1))
            if $r > $l {
                if (99_999 <= $l and $r <= 100_000) { $removed = ($removed + ($r - $l)) } else {
                    $frags = ($frags + 1)
                    $fbytes = ($fbytes + ($r - $l))
                }
            }
        }
        return {kept:0 dropped:0 kept_bytes:0 opened:1 opened_bytes:($end - $start)
            removed:$removed fragments:$frags fragment_bytes:$fbytes}
    }
    let half = (($hi - $lo) // 2)
    let a = (shift-walk $lo ($lo + $half) $page)
    let b = (shift-walk ($lo + $half) $hi $page)
    {kept:($a.kept + $b.kept) dropped:($a.dropped + $b.dropped)
        kept_bytes:($a.kept_bytes + $b.kept_bytes)
        opened:($a.opened + $b.opened) opened_bytes:($a.opened_bytes + $b.opened_bytes)
        removed:($a.removed + $b.removed) fragments:($a.fragments + $b.fragments)
        fragment_bytes:($a.fragment_bytes + $b.fragment_bytes)}
}
export def shift-stats [page:int] {
    let acc = (shift-walk 0 (leaves $page) $page)
    let summaries = ($acc.kept + $acc.dropped)
    let parts = ($acc.kept + $acc.fragments + 1)
    {leaves:(leaves $page) tree_nodes:(2 * (leaves $page) - 1)
        tree_bytes:((2 * (leaves $page) - 1) * $NODE)
        kept_summaries:$acc.kept dropped_summaries:$acc.dropped
        opened_leaves:$acc.opened opened_bytes:$acc.opened_bytes
        proof_old_bytes:(48 * $summaries + $acc.opened_bytes + 4 * $acc.opened)
        fragments:$acc.fragments fragment_bytes:$acc.fragment_bytes
        removed_bytes:$acc.removed inherited_bytes:($BASE - $acc.removed)
        literals:1 literal_bytes:1 output_parts:$parts merges:($parts - 1)
        new_nodes:($acc.fragments + 1 + ($parts - 1))
        new_node_bytes:(($acc.fragments + 1 + ($parts - 1)) * $NODE)}
}
def star [s:record authority:string retire:bool raw:int] {
    let image = ($authority == "Image")
    let detach = ($retire and (not $image))
    let independent = ($image or $detach)
    let val = ($raw // 10)
    let cmd = ($HEADER_SHIFT + $s.literal_bytes)
    let dir = $s.tree_bytes
    let base = ($val + $dir)
    let child = if $image { ($val + $dir + $HEADER_SHIFT) } else if $authority == "Log" { $cmd } else { ($cmd + $s.new_node_bytes) }
    let after = if $detach { ($val + $dir + $HEADER_SHIFT) } else { $child }
    let cold = ($base + 8 * $after)
    let protected = if $independent { $cold } else { ($base + 8 * ($val + $child - $s.literal_bytes)) }
    let prior_tree = (cd $dir 8)
    let install = if $independent { ($BASE + $dir) } else { 0 }
    let owner_write = ($prior_tree + $cmd + $s.new_node_bytes + $install)
    let hot_delta = ($prior_tree + $HEADER_SHIFT + $s.new_node_bytes + (if $install > 0 { $dir } else { 0 }))
    let site_read = ((cd $BASE 8) + $s.proof_old_bytes)
    let range = if $independent { [4096 8192] } else { [4095 8191] }
    let ws = ($range | get 0)
    let we = ($range | get 1)
    let first = (($ws // 1024) * 1024)
    let last = ([((cd $we 1024) * 1024) $BASE] | math min)
    let dp = ((cd $last 4096) - ($first // 4096))
    let metadata = if $independent { $HEADER_SHIFT } else { $child }
    let mp = (cd ($metadata + (window-evidence 1024 $ws $we)) 4096)
    {value:$val copies:8 versions:9 header:$HEADER_SHIFT command:$cmd directory:$dir
        base:$base child:$child cold:$cold protected:$protected independent:$independent
        prior_tree:$prior_tree install:$install owner_write:$owner_write hot_delta:$hot_delta
        site_read:$site_read data_packets:$dp metadata_packets:$mp extra_packets:($dp + $mp - 1)}
}
export def frame [st:record raw:int bulk:int] {
    let rate = (100 * $bulk)
    let small = ($raw - $bulk * ($raw // 10))
    let per = {|bytes| $small + (cd ($bulk * $bytes) $st.versions)}
    let install = if $st.install > 0 { $rate * $BASE } else { 0 }
    {bulk:$bulk bodies:[(do $per $st.protected) (do $per $st.cold)]
        hot_rate:($rate * $st.hot_delta)
        site_read:($rate * $st.site_read + $install)
        site_write:($rate * $st.owner_write)
        pool_read:(3 * $rate * $st.site_read + 2 * $install)
        pool_write:(2 * $rate * $st.owner_write + $rate * (cd $st.directory 8))
        extra_packets:$st.extra_packets}
}
# Array8/Uniform service bill.  The cold byte total cold*Q (up to 3e20)
# never has to be formed: Q is divisible by 10, so floor(r/5)-floor(r/10)
# and its derivative traffic are exact in i64 when written over the
# 6,048,000 B/s divisor.  share uses the unrounded cold c, not cold.
export def bill [cal:record slow:int body:int] {
    let growth = $cal.growth
    let per_frame = ($body + ($growth // 100) - $ONE + 3907)
    let g = (cd (100 * $per_frame * 4160) 4096)
    let h = ($growth * $DAY)
    let cst = ($g * (($cal.history_bytes // $growth) - $DAY))
    let cold2 = (cd ((500 * $ONE * $WEEK - $h) * 640) 128)
    let cold = ([$cst $cold2] | math max)
    let share = (cd $cst 5)
    let lane = ($cal.pb * 800 * $ONE)
    let slowlane = ($lane * $slow // 100)
    let s = ($slowlane * $WEEK)
    let case_a = ($cold <= 10 * $s)
    let cr0 = if $case_a { (cd $cold 6_048_000) } else { (cd ($cold - 5 * $s) 3_024_000) }
    let cr1 = if $case_a { (cd $cold 6_048_000) } else { $slowlane }
    let link0 = if $case_a { (cd ($cold + 5 * $h) 6_048_000) } else { (cd (2 * ($cold - 5 * $s) + 5 * $h) 6_048_000) }
    let ingress = (5 * $cr0 + $cr1 + (cd $h $WEEK))
    let restore = (cd (640 * $h + 128 * $cold) ($WEEK * 640))
    let archive = (cd $g 5)
    let stored = (4 * $h + 8 * $share)
    let audit = (cd $stored (30 * $DAY))
    let live_reads = ($cal.reads_bps - $cal.repair_bps - $cal.audit_bps + $growth - 200 * $ONE)
    let live_writes = ($cal.writes_bps - $cal.repair_bps)
    let write = ($live_writes + 8 * $archive + $restore)
    let fixed = ($live_reads + $ingress + $audit)
    let pair = ((cd $live_reads 2) + (cd $h (30 * $DAY)))
    let q = (cd ($QUERY * (64 * 16 + 144 * 4160)) (4096 * 64))
    let endp = ($cal.pb * 1280 * $ONE)
    let cap = ($cal.pb * 4000 * $ONE)
    let extra = ((cd $q 6) + (cd $share (30 * $DAY)))
    let src0 = ($link0 + $pair + $extra)
    let src1 = ($cr1 + $extra)
    let spent = ($fixed + $q + $write)
    let common = ((if $link0 > $lane {1} else {0}) + (if $cr1 > $slowlane {2} else {0}) + (if $ingress > $cal.pb * 1800 * $ONE {4} else {0}) + (if ($restore + $archive + $growth) > $cal.pb * 1920 * $ONE {8} else {0}))
    let blocked = (($common != 0) or ($src0 > $endp) or ($src1 > $endp) or ($spent > $cap))
    {body:$body stored:$stored read:($fixed + $q) write:$write query:$q
        link:[$link0 $cr1] source:[$src0 $src1] ingress:$ingress
        target:($restore + $archive + $growth) restore:$restore blocked:$blocked}
}
export def check [b:record f:record pb:int slow:int oracle:bool] {
    let q = if $oracle { 0 } else { $f.extra_packets * $OLD }
    let g = $f.hot_rate
    let day = ($g * $DAY)
    let repair = (cd $day (7 * $DAY))
    let audit = (cd $day (30 * $DAY))
    let read = ($b.read + $f.pool_read + $q + $repair + 4 * $audit + $g)
    let write = ($b.write + $f.pool_write + $repair)
    let source = (([$b.source] | flatten | math max) + (cd $q 6) + (cd $repair 2) + $audit + $g + $f.site_read)
    let target = ($b.target + $f.site_write + $repair)
    let link = [(($b.link | get 0) + (cd $repair 2)) ($b.link | get 1)]
    let ingress = ($b.ingress + $repair)
    let fits = ((not $b.blocked) and (($read + $write) <= $pb * 4_000_000_000) and ($source <= $pb * 1_280_000_000) and ($target <= $pb * 1_920_000_000) and ($ingress <= $pb * 1_800_000_000) and (($link | get 0) <= $pb * 800_000_000) and (($link | get 1) <= $pb * 800_000_000 * $slow // 100))
    {fits:$fits stored:($b.stored + 4 * $day) read:$read write:$write
        query:($b.query + $q) restore:($b.restore + $repair)
        source:$source target:$target ingress:$ingress link:$link}
}
export def edge-query [bytes:int] { (cd ($QUERY * (64 + 9 * $bytes)) (4 * 4096)) }
def pack-of [width:int records:int locator:int catalog:int unit:int isolated:bool] {
    let slots = if $isolated {80} else {1}
    let data_width = (nm $width $unit)
    let locator_width = (nm 4160 $unit)
    let data_records = (nm $records $slots)
    let locator_records = (nm $locator $slots)
    let allocated = ($data_width * $data_records + $locator_width * $locator_records)
    let units = ((cd ($allocated * 4096) 4160) + $catalog)
    {unit:$unit isolated:$isolated data_width:$data_width locator_width:$locator_width
        data_records:$data_records locator_records:$locator_records
        allocated:$allocated units:$units}
}
def pack-views [phys:record p:record] {
    if $p.data_width < 4160 or $p.data_width > 8192 { fail $"width ($p.data_width)" }
    if $phys.catalog_bytes != 576 { fail "catalog bytes" }
    if $phys.records == 0 or ($phys.records mod 25) != 0 or $phys.records > 225 { fail "record geometry" }
    if $phys.locator_records > 450 { fail "locator geometry" }
    if ($phys.views | length) != 9 { fail "view count" }
    mut tickets = 0
    mut metadata = 0
    mut accesses = 0
    mut maxa = 0
    mut i = 0
    for v in $phys.views {
        if $v.view != $i { fail "view order" }
        if not ($v.index_start < $p.locator_records * 4096) { fail "index start" }
        if not ($v.index_len > 0 and $v.index_len <= 200_000) { fail "index length" }
        let end = (cd ($v.index_start + $v.index_len) 4096)
        if $end > $p.locator_records { fail "unpaid cold fetch" }
        if ($end - ($v.index_start // 4096)) != $v.cold_records { fail "cold record count" }
        $tickets = ($tickets + $v.index_len)
        if $i > 0 {
            $metadata = ($metadata + 64 + $v.index_len)
            $accesses = ($accesses + $v.cold_records)
            $maxa = ([$maxa $v.cold_records] | math max)
        }
        $i = ($i + 1)
    }
    let memory = (cd ($QUERY * $metadata) (8 * 4096))
    let read_inc = ((edge-query $p.data_width) - $OLD)
    $p | merge {tickets:$tickets metadata_bytes:$metadata locator_accesses:$accesses
        max_accesses:$maxa memory_bps:$memory read_increment:$read_inc}
}
export def charge [p:record ppm:int extra:bool worst:bool] {
    let a = if $worst { (8 * $p.max_accesses) } else { $p.locator_accesses }
    ($p.read_increment
        + (cd ((edge-query $p.locator_width) * $a * $ppm) (8 * $ONE))
        + (if $extra { (edge-query $p.locator_width) } else {0}))
}
export def price [case:record physical:int] {
    let o = $case.oracle
    let read = ($o.read + $physical + $case.memory + $case.verification)
    let write = ($o.write + 2 * $case.temporary)
    let source = ($o.source + (cd $physical 6) + $case.memory + $case.verification)
    let target = ($o.target + $case.temporary)
    let fits = ($o.fits
        and (($read + $write) <= $case.pb * 4_000_000_000)
        and ($source <= $case.pb * 1_280_000_000)
        and ($target <= $case.pb * 1_920_000_000))
    {fits:$fits stored:$o.stored read:$read write:$write
        query:($o.query + $physical + $case.memory) restore:$o.restore
        source:$source target:$target ingress:$o.ingress link:$o.link}
}
def adjust [p:record layout:string detach:bool replace:bool churn:bool raw:int bulk:int old:list] {
    let copies = if ($layout == "Image" or $detach) {9} else {1}
    let credit = if $replace { ($copies * ($raw // 10)) } else {0}
    let body = (($old | get (if $replace {1} else {0})) + (cd ($bulk * ($p.units - $credit)) 9))
    let hz = ($bulk * 100)
    let div = if $churn {1} else {9}
    {body:$body bulk:$bulk verification:(cd ($hz * (900_000 + $p.tickets)) $div)
        temporary_write_per_owner:(cd ($hz * $p.allocated) $div)}
}
# The maximum integer miss rate: one fitting test at the independent
# inversion, plus the next millionth, establishes maximality directly.
export def case-limit [case:record p:record] {
    if not (price $case (charge $p 0 false false)).fits { return null }
    let start = (price $case $p.read_increment)
    let room1 = ($case.pb * 4_000_000_000 - $start.read - $start.write)
    let room2 = (($case.pb * 1_280_000_000 - $start.source) * 6
        + 6 * (cd $p.read_increment 6) - $p.read_increment)
    let room = ([$room1 $room2] | math min)
    let per = ((edge-query $p.locator_width) * $p.locator_accesses)
    let bound = ([((($room * 8 * $ONE) // $per)) $ONE] | math min)
    if not (price $case (charge $p $bound false false)).fits { fail $"limit below bound ($bound)" }
    if $bound < $ONE and (price $case (charge $p ($bound + 1) false false)).fits {
        fail $"limit not maximal ($bound)"
    }
    $bound
}
def same [got:any want:any] { $got == $want }
def plan-check [plan:record] {
    if $plan.page != 1024 or $plan.siblings != 8 or $plan.bodies != 9 { fail "plan shape" }
    if $plan.bytes != $BASE or $plan.window != 4096 { fail "plan window" }
    if $plan.guards != 64 or $plan.locator != 64 { fail "plan guards" }
    if $plan.slots != $SLOTS { fail "plan slots" }
    if $plan.retained_pb != [2 10] or $plan.links != [100 25] { fail "plan scale" }
    if $plan.query_bps != $QUERY or $plan.original_record_bps != $OLD { fail "plan rates" }
    if $plan.cold_miss_ppm != $PPM { fail "plan thresholds" }
    if ($plan.profiles != ["Log" "Tree" "Image"] or $plan.families != ["One" "Spread" "Wide" "Twin" "Private" "Fresh"]) { fail "plan profiles" }
    true
}
def bulk-list [mix:record] {
    let b = ($mix.primary.timing.rows | where {|r| ($r.id mod 4) == 2} | sort-by id)
    if ($b | length) != 48 { fail "State calendar count" }
    if (($b | get id) != (0..47 | each {|i| 4 * $i + 2})) { fail "State IDs" }
    $b | get case.bulk
}
export def calendars [mix:record pb:int] {
    0..47 | each {|i|
        let cal = ($mix.costs | where {|c| $c.id == (4 * $i + 2) and $c.pb == $pb})
        if ($cal | length) != 1 { fail $"calendar ($pb) ($i)" }
        $cal | first
    }
}
# Replay one 022 layout that Edge reuses.  The same State ID 4i+2 and the
# same four bill masks are recomputed, not copied from the row.
def prior-row [l:record pb:int slow:int body:int cals:record bulks:list cost:record] {
    let scenario = if $body == $ONE {"Raw"} else {"Blend"}
    let want = ($cost.rows | where {|r| ($r.page == 1024) and ($r.shape == "Shift") and ($r.layout == $l.layout) and ($r.siblings == 8) and (($r.detach | into bool) == $l.detach) and ($r.pb == $pb) and ($r.slow == $slow) and ($r.scenario == $scenario)} | first)
    let list = ($cals | get (if $pb == 2 {"2"} else {"10"}))
    mut masks = [0 0 0 0]
    mut cell47 = []
    for i in 0..47 {
        let f = (frame $l.star $l.raw ($bulks | get $i))
        for j in [0 1] {
            let b = (bill ($list | get $i) $slow ($f.bodies | get $j))
            for oc in [false true] {
                let cell = (check $b $f $pb $slow $oc)
                if $cell.fits { $masks = ($masks | update ($j + (if $oc {2} else {0})) {|m| $m | bits or (1 | bits shl $i)}) }
                if $i == 47 { $cell47 = ($cell47 | append {label:($j + (if $oc {2} else {0})) cell:$cell}) }
            }
        }
    }
    let group_got = ([0 16 32] | each {|i| frame $l.star $l.raw ($bulks | get $i)})
    let cells_ok = ($cell47 | all {|e| $e.cell == ($want.case190 | where {|c| ($c | get 0) == $e.label} | first | get 1)})
    {masks_ok:($masks == $want.masks) pass_ok:(($masks | each {|m| popcount $m}) == $want.pass)
        groups_ok:(same $group_got $want.groups) cells_ok:$cells_ok}
}
export def star-list [s:record] {
    mut out = []
    for c in [{layout:"Log" detach:false} {layout:"Log" detach:true} {layout:"Tree" detach:false} {layout:"Tree" detach:true} {layout:"Image" detach:false}] {
        for raw in [$ONE 625_000] {
            $out = ($out | append {layout:$c.layout detach:$c.detach raw:$raw star:(star $s $c.layout $c.detach $raw)})
        }
    }
    $out
}
def prior-check [cost:record mix:record s:record bulks:list] {
    let cals = { "2": (calendars $mix 2), "10": (calendars $mix 10) }
    let stars = (star-list $s)
    mut combos = []
    for l in $stars {
        for pb in [2 10] {
            for slow in [100 25] {
                $combos = ($combos | append {l:$l pb:$pb slow:$slow body:$l.raw})
            }
        }
    }
    let runs = ($combos | each {|c| prior-row $c.l $c.pb $c.slow $c.body $cals $bulks $cost})
    let ok = ($runs | all {|r| $r.masks_ok and $r.pass_ok and $r.cells_ok and $r.groups_ok})
    {rows:($runs | length) masks_ok:($runs | all {|r| $r.masks_ok})
        pass_ok:($runs | all {|r| $r.pass_ok}) cell190_ok:($runs | all {|r| $r.cells_ok})
        groups_ok:($runs | all {|r| $r.groups_ok}) ok:$ok}
}
def check-row [row:record phys:record cals:list bulks:list stars:list] {
    if ($row.pack.unit not-in [1 512 4096]) or ($row.pb not-in [2 10]) or ($row.slow not-in [100 25]) { fail "scale outside plan" }
    if ($row.layout == "Image" and $row.detach) { fail "detached image" }
    let p = (pack-views $phys (pack-of $phys.width $phys.records $phys.locator_records $phys.catalog_bytes $row.pack.unit $row.pack.isolated))
    let raw = if $row.scenario == "Raw" { $ONE } else { 625_000 }
    let st = ($stars | where {|x| $x.layout == $row.layout and $x.detach == $row.detach and $x.raw == $raw} | first)
    mut masks = [0 0 0 0 0 0 0]
    mut limits = []
    mut groups = []
    for i in 0..47 {
        let bulk = ($bulks | get $i)
        let f = (frame $st.star $raw $bulk)
        let adj = (adjust $p $row.layout $row.detach $row.replace $row.churn $raw $bulk $f.bodies)
        if ($i mod 16) == 0 { $groups = ($groups | append $adj) }
        let case = {oracle:(check (bill ($cals | get $i) $row.slow $adj.body) $f $row.pb $row.slow true)
            memory:$p.memory_bps verification:$adj.verification temporary:$adj.temporary_write_per_owner pb:$row.pb}
        let lim = (case-limit $case $p)
        $limits = ($limits | append {i:$i lim:$lim})
        for j in 0..4 {
            if ($lim != null and $lim >= ($PPM | get $j)) { $masks = ($masks | update $j {|m| $m | bits or (1 | bits shl $i)}) }
        }
        if (price $case (charge $p $ONE true false)).fits { $masks = ($masks | update 5 {|m| $m | bits or (1 | bits shl $i)}) }
        if (price $case (charge $p $ONE false true)).fits { $masks = ($masks | update 6 {|m| $m | bits or (1 | bits shl $i)}) }
    }
    let limseq = ($limits | sort-by i | get lim)
    let bulk47 = ($bulks | get 47)
    let f47 = (frame $st.star $raw $bulk47)
    let adj47 = (adjust $p $row.layout $row.detach $row.replace $row.churn $raw $bulk47 $f47.bodies)
    let q47 = (check (bill ($cals | get 47) $row.slow $adj47.body) $f47 $row.pb $row.slow true)
    let base = {oracle:$q47 memory:$p.memory_bps verification:$adj47.verification temporary:$adj47.temporary_write_per_owner pb:$row.pb}
    let hit = (price $base $p.read_increment)
    let miss = (price $base (charge $p $ONE false false))
    let has_null = (($limseq | where {|x| $x == null} | length) > 0)
    let all = if $has_null { null } else { $limseq | math min }
    let stars_n = (cd ($row.pb * 1_000_000_000_000_000) 900_000)
    {
        ok:((same $p $row.pack) and (same $limseq $row.limits) and (same $masks $row.masks)
            and (same ($masks | each {|m| popcount $m}) $row.pass) and (same $all $row.all_limit)
            and (same $groups $row.groups) and (same $hit $row.case190_hit) and (same $miss $row.case190_miss)
            and (($stars_n * ($p.tickets + 576)) == $row.resident_bytes)
            and ((2 * $p.allocated) == $row.temporary_bytes))
        pack_ok:(same $p $row.pack) limits_ok:(same $limseq $row.limits) masks_ok:(same $masks $row.masks)
        pass_ok:(same ($masks | each {|m| popcount $m}) $row.pass) all_ok:(same $all $row.all_limit)
        groups_ok:(same $groups $row.groups) hit_ok:(same $hit $row.case190_hit) miss_ok:(same $miss $row.case190_miss)
        resident_ok:(($stars_n * ($p.tickets + 576)) == $row.resident_bytes)
        temp_ok:((2 * $p.allocated) == $row.temporary_bytes)
        layout:$row.layout pass:($masks | each {|m| popcount $m}) hit:$hit.fits miss:$miss.fits
        cap47:($limseq | get 47) all:$all
        packkey:$"($p.unit)/($p.isolated)/($p.data_width)/($p.locator_width)/($p.data_records)/($p.locator_records)/($p.allocated)/($p.units)/($p.tickets)/($p.metadata_bytes)/($p.locator_accesses)/($p.max_accesses)/($p.memory_bps)/($p.read_increment)"
    }
}
def add7 [rows:list] {
    $rows | reduce -f [0 0 0 0 0 0 0] {|v a| $a | enumerate | each {|e| ($e.item + ($v | get $e.index))}}
}
export def prices [data:path] {
    let dir = ($data | path expand)
    let sha = {|f| (open --raw ($dir | path join $f) | hash sha256)}
    let plan: record = (open --raw ($dir | path join "profile.frozen.json") | from json)
    let mix: record = (open --raw ($dir | path join "mix.json") | from json)
    let physical: record = (open --raw ($dir | path join "physical.out") | from json)
    let price: record = (open --raw ($dir | path join "price.out") | from json)
    let cost: record = (open --raw ($dir | path join "cost.out") | from json)
    if not (plan-check $plan) { fail "plan fields" }
    if (do $sha "profile.frozen.json") != $price.plan_sha256 { fail "plan digest" }
    if (do $sha "cost.frozen.md") != $price.cost_sha256 { fail "cost digest" }
    if (do $sha "protocol.frozen.md") != $physical.protocol_sha256 { fail "protocol digest" }
    if (do $sha "cost.out") != $price.prior_sha256 or (do $sha "physical.out") != $price.physical_sha256 { fail "input digests" }
    if (do $sha "mix.json") != $plan.mix_sha256 or (do $sha "ledger.ndjson") != $plan.ledger_sha256 { fail "splice digests" }
    if $price.qualification_evidence or $physical.qualification_evidence { fail "qualification flag" }
    if ($price.rows | length) != 5760 { fail "alternative count" }
    if ($physical.rows | length) != 72 { fail "physical row count" }
    if $price.miss_ppm != $PPM { fail "price thresholds" }
    let s = (shift-stats 1024)
    let frozen = ($cost.stats | where {|x| $x.page == 1024 and $x.shape == "Shift"} | first)
    let stats_ok = ([$s.tree_bytes $s.proof_old_bytes $s.new_node_bytes $s.kept_summaries
        $s.opened_bytes $s.literal_bytes] == [$frozen.tree_bytes $frozen.proof_old_bytes
        $frozen.new_node_bytes $frozen.kept_summaries $frozen.opened_bytes $frozen.literal_bytes])
    let bulks = (bulk-list $mix)
    let cals = { "2": (calendars $mix 2), "10": (calendars $mix 10) }
    let prior = (if $stats_ok { prior-check $cost $mix $s $bulks } else { fail "frontier stats" })
    let stars = (star-list $s)
    let summaries = ($price.rows | enumerate | par-each {|e|
        let row = $e.item
        let phys = ($physical.rows | where {|x| $x.family == "One" and $x.name == $row.placement} | first)
        if $phys.kind != $row.kind { fail $"placement kind ($row.placement)" }
        (check-row $row $phys (if $row.pb == 2 { ($cals | get "2") } else { ($cals | get "10") }) $bulks $stars) | merge {idx:$e.index}
    })
    let bad = ($summaries | where {|x| not $x.ok})
    let pass_totals = (add7 ($summaries | get pass))
    let by_layout = (["Log" "Tree" "Image"] | each {|l|
        let rs = ($summaries | where {|x| $x.layout == $l})
        {layout:$l rows:($rs | length) pass:(add7 ($rs | get pass))}
    })
    let full_counts = (0..6 | each {|j| ($summaries | where {|x| ($x.pass | get $j) == 48} | length)})
    let caps = ($summaries | get cap47)
    let cap_null = ($caps | where {|x| $x == null} | length)
    let cap_max = ($caps | where {|x| $x == $ONE} | length)
    let sig = ($summaries | sort-by idx | each {|x| $x | select idx layout pass hit miss cap47 all packkey | to json -r } | str join "\n" | hash sha256)
    let checks = {
        pack:($summaries | all {|x| $x.pack_ok}) limits:($summaries | all {|x| $x.limits_ok})
        masks:($summaries | all {|x| $x.masks_ok}) pass:($summaries | all {|x| $x.pass_ok})
        all_limit:($summaries | all {|x| $x.all_ok}) groups:($summaries | all {|x| $x.groups_ok})
        case190_hit:($summaries | all {|x| $x.hit_ok}) case190_miss:($summaries | all {|x| $x.miss_ok})
        resident:($summaries | all {|x| $x.resident_ok}) temporary:($summaries | all {|x| $x.temp_ok})
    }
    let all_ok = (($bad | length) == 0) and ($checks | values | all {|x| $x}) and $prior.ok and ($summaries | length) == 5760
    {
        schema:"qoredb-edge/prices/v1" qualification_evidence:false
        plan_sha256:$price.plan_sha256 cost_sha256:$price.cost_sha256
        prior_sha256:$price.prior_sha256 physical_sha256:$price.physical_sha256
        plan:{page:$plan.page siblings:$plan.siblings bodies:$plan.bodies window:$plan.window
            guards:$plan.guards locator:$plan.locator slots:$plan.slots
            retained_pb:$plan.retained_pb links:$plan.links query_bps:$plan.query_bps
            original_record_bps:$plan.original_record_bps cold_miss_ppm:$plan.cold_miss_ppm}
        prior:$prior stats_ok:$stats_ok
        edge:{rows:($summaries | length) cases:48 masks:7
            packs:($summaries | get packkey | uniq | length)
            thresholds:$PPM pass_totals:$pass_totals masks_full:$full_counts
            by_layout:$by_layout
            case190:{hit_fits:($summaries | where {|x| $x.hit} | length)
                miss_fits:($summaries | where {|x| $x.miss} | length)
                cap47:{null:$cap_null one_million:$cap_max below_n:(($summaries | length) - $cap_null - $cap_max)}}
            checks:$checks failures:($bad | length) rows_sha256:$sig}
        ok:$all_ok
    }
}
export def main [data:path] { prices $data | to json -r }
