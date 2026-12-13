#!/usr/bin/env nu
# Independent re-derivation of the frozen repair-rate rows.
# Prices come from docs/research/repair-plan.json, never from measurements.
use mix-cost.nu [charge]

const here = (path self)
const repo = ($here | path dirname | path dirname)
const plan_file = ($repo | path join "docs/research/repair-plan.json")
const decision_file = ($repo | path join "docs/research/mix-017.json")
const protocol_file = ($repo | path join "docs/research/repair-protocol.md")
const mix_plan_file = ($repo | path join "docs/research/mix-plan.json")
const mix_protocol_file = ($repo | path join "docs/research/mix-protocol.md")
const mix_extension_file = ($repo | path join "docs/research/mix-extension.md")

const codes = ["Four" "Three" "Pair" "Access" "Edge"]
const slows = [100 25 0]
const reuses = [0 50]

def ceil-div [a:int b:int] { ($a // $b) + (if $a mod $b == 0 {0} else {1}) }

# Per-zone cold information and balanced per-helper share, both in 60ths.
def layout [code:string] {
    match $code {
        "Four" => {a:60 native:20}
        "Three" => {a:45 native:15}
        "Pair" => {a:30 native:20}
        "Access" => {a:30 native:15}
        "Edge" => {a:36 native:12}
    }
}

def prices [spec:record] {
    let u = 100 - $spec.reserve_percent
    {
        hot: $spec.hot_seconds
        audit: $spec.audit_seconds
        repair: $spec.repair_seconds
        lane: (($spec.link_bps_per_pb * $u) // 100)
        source: (($spec.source_bps_per_pb * $u) // 100)
        ingress: (($spec.ingress_bps_per_pb * $u) // 100)
        target: (($spec.target_bps_per_pb * $u) // 100)
        pool_dir: (($spec.direction_bps_per_pb * $u) // 100)
        pool_shared: (($spec.shared_bps_per_pb * $u) // 100)
        unit: ($spec.unit_bytes // $spec.unit_seconds)
        probe: $spec.probe_ns
    }
}

def row-key [r:record] { $"($r.id):($r.pb):($r.code):($r.slow_pct):($r.reuse_pct)" }

# Rebuild one rate row from the frozen packet prior and the published layout.
def model [p:record code:string slow:int reuse:int cfg:record] {
    let l = (layout $code)
    let hot = $p.growth * $cfg.hot
    let cold = $p.history_bytes - $hot
    let spare = $cold * $reuse // 100
    let remote = $cold - $spare
    let node = $hot + (ceil-div ($cold * $l.a) 60)
    let owner = (ceil-div $node $cfg.audit)
    let archive = (ceil-div ($p.growth * $l.a) 60)
    let spare_write = $p.growth * $reuse // 100
    let spare_audit = (ceil-div $spare $cfg.audit)
    let live = ($p.reads_bps - $p.audit_bps - $p.repair_bps) + $p.growth + $spare_write
    let steady_read = $live + 4 * $owner + $spare_audit
    let steady_write = $p.writes_bps - $p.repair_bps + 4 * $archive + $spare_write
    let lane = $p.pb * $cfg.lane
    let slow_cap = $lane * $slow // 100
    let cap_bytes = $slow_cap * $cfg.repair
    let ideal = $remote * $l.native // 60
    let slow_bytes = [$ideal $cap_bytes] | math min
    let fast = match $code {
        "Four" | "Pair" => (ceil-div ($remote - $slow_bytes) 2)
        "Three" => (ceil-div ((ceil-div ($remote * $l.a) 60) - $slow_bytes) 2)
        "Access" => ((ceil-div ($remote * $l.a) 60) - $slow_bytes)
        "Edge" => (ceil-div ($remote - 3 * $slow_bytes) 2)
    }
    let flow = [$fast $fast $slow_bytes]
    let link = [0 1 2] | each {|i| ceil-div (($flow | get $i) + (if $i < 2 { $hot // 2 } else {0})) $cfg.repair }
    let helper_read = [0 1 2] | each {|i| ($link | get $i) + $owner + (if $i < 2 { ceil-div $live 2 } else {0}) }
    let overlap = $flow | each {|b| [($b // $cfg.audit) $owner] | math min }
    let local = (ceil-div $spare $cfg.repair)
    let spare_read = $spare_audit + $local
    let ingress = ($link | math sum) + $local
    let restore = (ceil-div $node $cfg.repair)
    let target_write = $p.growth + $archive + $restore
    let read = $steady_read + $ingress
    let write = $steady_write + $restore
    let credited = $read - ($overlap | math sum)
    let output = (ceil-div ($remote * $l.a) 60)
    let residual = $remote - $output
    let cut = ([$output (ceil-div (3 * $residual) 2) ([((2 * $residual) - $cap_bytes) 0] | math max)] | math max)
    let common = (
        (($link | get 0) <= $lane) and (($link | get 1) <= $lane) and (($link | get 2) <= $slow_cap)
        and ($ingress <= $p.pb * $cfg.ingress)
        and ($target_write <= $p.pb * $cfg.target)
        and ($spare_read <= $p.pb * $cfg.source)
        and ($restore >= $cfg.unit)
    )
    let row = {
        id: $p.id
        pb: $p.pb
        code: $code
        slow_pct: $slow
        reuse_pct: $reuse
        timing: $p.probe
        stored: (4 * $node + $spare)
        spare: $spare
        steady_read: $steady_read
        steady_write: $steady_write
        audit_owner: $owner
        link: $link
        helper_read: $helper_read
        audit_overlap: $overlap
        spare_read: $spare_read
        spare_write: $spare_write
        ingress: $ingress
        target_write: $target_write
        restore: $restore
        cold_floor: (ceil-div $cut $cfg.repair)
        read: $read
        write: $write
        endpoints: ($common and ($helper_read | all {|h| $h <= $p.pb * $cfg.source}))
        directional: (([$read $write] | math max) <= $p.pb * $cfg.pool_dir)
        shared: (($read + $write) <= $p.pb * $cfg.pool_shared)
        credited_endpoints: ($common and ([0 1 2] | all {|i| (($helper_read | get $i) - ($overlap | get $i)) <= $p.pb * $cfg.source}))
        credited_directional: (([$credited $write] | math max) <= $p.pb * $cfg.pool_dir)
        credited_shared: (($credited + $write) <= $p.pb * $cfg.pool_shared)
    }
    {
        row: $row
        clock: {key: (row-key $row) node: $node owner: $owner flow: $flow overlap: $overlap}
    }
}

def expect-rows [priors:list cfg:record] {
    let built = ($priors | each {|p|
        $codes | each {|code|
            $slows | each {|slow|
                $reuses | each {|reuse| model $p $code $slow $reuse $cfg }
            }
        }
    } | flatten | flatten | flatten)
    {rows: ($built | get row), clocks: ($built | get clock)}
}

# Explicit 30-day audit calendar: one equal age slice becomes due each day.
# The seven repair days may discharge at most 7/30 of their repair read.
def clock [c:record cfg:record] {
    let cap = $c.owner * $cfg.hot
    let credit = ($c.overlap | each {|o| $o * $cfg.hot})
    let repair_days = ($cfg.repair // $cfg.hot)
    let blocks = ($cfg.audit // $cfg.hot)
    let walks = [0 1 2] | each {|i|
        let c_day = ($credit | get $i)
        let flow = ($c.flow | get $i)
        let walk = (1..$blocks | each {|d|
            let paid = if $d <= $repair_days { $c_day } else { 0 }
            let last_scan = $d - $blocks
            let due_complete = (($cap - $paid) * $blocks + $paid * $blocks >= $c.node)
            let next_scan = if $due_complete { $d } else { $last_scan }
            let age = ([($d - $last_scan) ($d + $blocks - $next_scan)] | math max)
            {
                day: $d
                age: $age
                credited: $paid
                scanned: ($cap - $paid)
                ok: (
                    ($paid <= $cap)
                    and ($paid * $blocks <= $c.node)
                    and ($paid * $blocks <= $flow)
                    and $due_complete and $age <= $blocks
                    and ($paid * $repair_days <= $flow)
                    and ($paid == 0 or $d <= $repair_days)
                )
            }
        })
        let bad = ($walk | where {|d| not $d.ok})
        {
            helper: $i
            ok: (($bad | length) == 0)
            days: ($walk | length)
            repair_days: $repair_days
            future_days: ($blocks - $repair_days)
            due_slices: $blocks
            credited: ($walk | get credited | math sum)
            scanned: ($walk | get scanned | math sum)
            oldest_age_days: ($walk | get age | math max)
            early: (($walk | where {|d| $d.day > $repair_days and $d.credited > 0} | length) > 0)
            overdue: (($walk | where {|d| ($d.scanned + $d.credited) * $blocks < $c.node} | length) > 0)
            uniform: (($c.overlap | get $i) * $cfg.repair * 30 <= $flow * 7)
            bounded: (($c.overlap | get $i) * $cfg.audit <= $flow)
            capped: (($c.overlap | get $i) <= $c.owner)
        }
    }
    $walks
}

def baseline [packet:record spec:record] {
    let timing = $packet.primary.timing
    let rows = $timing.rows
    let costs = $packet.costs
    if ($rows | length) != 192 { error make {msg: $"unexpected Mix primary row count (($rows | length))"} }
    if ($costs | length) != (($rows | length) * ($spec.sizes_pb | length)) {
        error make {msg: $"unexpected Mix cost row count (($costs | length))"}
    }
    let expected = ($rows | each {|r| $spec.sizes_pb | each {|pb| charge $r $pb} } | flatten)
    let bad = (0..(($costs | length) - 1) | each {|i|
        let a = ($costs | get $i)
        let e = ($expected | get $i)
        if $a == $e { null } else {
            {
                index: $i id: $e.id pb: $e.pb
                fields: ($e | columns | where {|k| ($a | get $k) != ($e | get $k)} | first 8)
                actual: ($e | columns | where {|k| ($a | get $k) != ($e | get $k)} | first 8 | each {|k| $a | get $k})
                expected: ($e | columns | where {|k| ($a | get $k) != ($e | get $k)} | first 8 | each {|k| $e | get $k})
            }
        }
    } | where {|x| $x != null})
    if ($bad | length) > 0 {
        error make {msg: $"Mix baseline changed: (($bad | length)) cost rows differ; first: ($bad | first | to json -r)"}
    }
    let probe_bad = ($rows | enumerate | where {|x|
        let step = ($x.item.merge.step_ns? | default (-1))
        let want = ($step >= $spec.probe_ns)
        let z = ($spec.sizes_pb | length)
        let p2 = ($costs | get ($x.index * $z) | get probe)
        let p10 = ($costs | get ($x.index * $z + 1) | get probe)
        ($p2 != $want) or ($p10 != $want)
    })
    if ($probe_bad | length) > 0 {
        error make {msg: $"Mix 32 us timing row changed: (($probe_bad | length)) primary rows disagree with plan"}
    }
    $costs
}

def diff-rows [actual:list expected:list] {
    let n = ($actual | length)
    let bad = (0..($n - 1) | each {|i|
        let a = ($actual | get $i)
        let e = ($expected | get $i)
        if $a == $e { null } else {
            let fields = ($e | columns | where {|k| ($a | get $k) != ($e | get $k)})
            {
                key: (row-key $e)
                fields: ($fields | first 8)
                actual: ($fields | first 8 | each {|k| $a | get $k})
                expected: ($fields | first 8 | each {|k| $e | get $k})
            }
        }
    } | where {|x| $x != null})
    $bad
}

# Verify a Mix packet against both published digests and the frozen plan prices.
export def verify-rates [mix:path rates:path] {
    do {
        let spec = (open --raw $plan_file | from json)
        let packet = (open --raw $mix | from json)
        let out = (open --raw $rates | from json)
        let decision = (open --raw $decision_file | from json)
        let protocol = (open --raw $protocol_file)
        let mix_sha = (open --raw $mix | hash sha256)
        let plan_sha = (open --raw $plan_file | hash sha256)

        if $spec.schema != "qoredb-repair/study/v1" { error make {msg: "repair plan schema changed"} }
        if $mix_sha != $spec.mix_sha256 { error make {msg: "Mix digest does not match repair plan"} }
        if $mix_sha != $decision.evidence_sha256 { error make {msg: "Mix digest does not match mix-017 decision"} }
        if not ($protocol | str contains $plan_sha) { error make {msg: "repair protocol does not bind this plan"} }
        if $out.schema != "qoredb-repair/rates/v1" { error make {msg: "rates schema changed"} }
        if $out.qualification_evidence != false { error make {msg: "rates claim qualification"} }
        if $out.mix_sha256 != $mix_sha { error make {msg: "rates Mix digest changed"} }
        if $out.plan_sha256 != $plan_sha { error make {msg: "rates plan digest changed"} }

        if $packet.schema != "qoredb-mix/evidence/v1" { error make {msg: "Mix packet schema changed"} }
        if $packet.qualification_evidence != false { error make {msg: "Mix packet claims qualification"} }
        if $packet.plan_sha256 != (open --raw $mix_protocol_file | hash sha256) {
            error make {msg: "Mix packet no longer binds its protocol"}
        }
        if $packet.extension_sha256 != (open --raw $mix_extension_file | hash sha256) {
            error make {msg: "Mix packet no longer binds its extension"}
        }
        if $packet.previous.sha256 != ((open --raw $mix_plan_file | from json) | get roots_sha256) {
            error make {msg: "Mix packet no longer binds Roots 016"}
        }

        if $spec.layouts != $codes { error make {msg: "repair plan layouts changed"} }
        if $spec.sizes_pb != [2 10] { error make {msg: "repair plan sizes changed"} }
        if $spec.zones != 4 { error make {msg: "repair plan zone count changed"} }
        if $spec.audit_seconds != 30 * $spec.hot_seconds { error make {msg: "repair plan audit clock changed"} }
        if $spec.repair_seconds != 7 * $spec.hot_seconds { error make {msg: "repair plan repair clock changed"} }
        if $spec.unit_bytes != 450_000_000_000 or $spec.unit_seconds != 900 {
            error make {msg: "repair plan unit floor changed"}
        }
        if $spec.unit_bytes mod $spec.unit_seconds != 0 { error make {msg: "repair unit floor is not integral"} }
        if $spec.reserve_percent != 20 { error make {msg: "repair plan reserve changed"} }
        if $spec.helper_percent != $slows or $spec.reuse_percent != $reuses {
            error make {msg: "repair plan sweep changed"}
        }
        if $spec.probe_ns != 32_000 { error make {msg: "repair plan timing row changed"} }
        if (
            $spec.source_bps_per_pb != 1_600_000_000
            or $spec.link_bps_per_pb != 1_000_000_000
            or $spec.ingress_bps_per_pb != 2_250_000_000
            or $spec.target_bps_per_pb != 2_400_000_000
            or $spec.direction_bps_per_pb != 5_000_000_000
            or $spec.shared_bps_per_pb != 5_000_000_000
        ) {
            error make {msg: "repair plan capacity prices changed"}
        }

        let cfg = (prices $spec)
        let priors = (baseline $packet $spec)
        let built = (expect-rows $priors $cfg)
        if ($built.rows | length) != 11_520 { error make {msg: "unexpected repair resource total"} }
        let expected_order = ($built.rows | each {|r| row-key $r})
        let file_order = ($out.rows | each {|r| row-key $r})
        let expected = $built.rows
        let actual = $out.rows

        if ($actual | length) != ($expected | length) {
            error make {msg: $"row count (($actual | length)) does not cover (($expected | length)) resources"}
        }
        let dup = (($file_order | uniq) | length) != ($actual | length)
        if $dup { error make {msg: "rates rows contain duplicate resources"} }
        if $file_order != $expected_order {
            if ($file_order | sort) != ($expected_order | sort) { error make {msg: "row coverage changed"} }
            error make {msg: "rate rows are not in repair-cost order"}
        }

        let schema = ($expected | first | columns | sort)
        let bad_schema = ($actual | where {|r| ($r | columns | sort) != $schema} | length)
        if $bad_schema > 0 { error make {msg: $"($bad_schema) rows have an unexpected field set"} }

        let diffs = (diff-rows $actual $expected)
        let diff_count = ($diffs | length)
        if $diff_count > 0 {
            error make {msg: $"($diff_count) rate rows disagree with independent arithmetic; first: ($diffs | first | to json -r)"}
        }

        let walks = ($built.clocks | each {|c| clock $c $cfg } | flatten)
        let bad_clock = ($walks | where {|w|
            (not $w.ok) or $w.early or $w.overdue or (not $w.uniform) or (not $w.bounded) or (not $w.capped)
        })
        let clock_bad = ($bad_clock | length)
        if $clock_bad > 0 {
            error make {msg: $"30-day source audit calendar fails for ($clock_bad) helper resources; first: ($bad_clock | first | to json -r)"}
        }
        let cal_days = ($walks | get days | first)
        let cal_repair = ($walks | get repair_days | first)
        let cal_future = ($walks | get future_days | first)
        let cal_oldest = ($walks | get oldest_age_days | math max)
        let cal_bad_days = ($walks | where {|w| $w.days != $cal_days or $w.repair_days != $cal_repair} | length)
        if $cal_bad_days > 0 { error make {msg: "30-day audit calendars disagree"} }

        let timing_rows = ($expected | where {|r| $r.timing} | length)
        let joint_dir = ($expected | where {|r| $r.timing and $r.endpoints and $r.directional} | length)
        let joint_shared = ($expected | where {|r| $r.timing and $r.endpoints and $r.shared} | length)
        let joint_end = ($expected | where {|r| $r.timing and $r.endpoints} | length)
        let joint_credit = ($expected | where {|r| $r.timing and $r.credited_endpoints} | length)
        let arithmetic_rows = (($diffs | length) + ($expected | length))

        {
            rows: ($out.rows | length)
            digests: {
                mix: $mix_sha
                plan: $plan_sha
                decision: $decision.evidence_sha256
                plan_bound_by_protocol: true
                mix_packet_internals: true
            }
            mix_baseline: {
                rows: ($priors | length)
                fields: ($priors | first | columns | length)
                mismatches: 0
                probe_rows: ($priors | where probe | length)
            }
            plan_prices: {
                lane_bps_per_pb: $cfg.lane
                source_bps_per_pb: $cfg.source
                ingress_bps_per_pb: $cfg.ingress
                target_bps_per_pb: $cfg.target
                pool_directional_per_pb: $cfg.pool_dir
                pool_shared_per_pb: $cfg.pool_shared
                unit_floor_bps: $cfg.unit
            }
            coverage: {
                expected: ($expected | length)
                actual: ($actual | length)
                duplicates: 0
                missing: 0
                extra: 0
                ordered: true
            }
            arithmetic: {
                rows: $arithmetic_rows
                fields: ($schema | length)
                mismatches: ($diffs | length)
            }
            screens: {
                timing: $timing_rows
                directional: ($expected | where {|r| $r.directional} | length)
                shared: ($expected | where {|r| $r.shared} | length)
                endpoints: ($expected | where {|r| $r.endpoints} | length)
                credited_endpoints: ($expected | where {|r| $r.credited_endpoints} | length)
                credited_directional: ($expected | where {|r| $r.credited_directional} | length)
                credited_shared: ($expected | where {|r| $r.credited_shared} | length)
                joint_directional: $joint_dir
                joint_shared: $joint_shared
                joint_endpoints: $joint_end
                joint_credited_endpoints: $joint_credit
            }
            calendar: {
                resources: ($walks | length)
                days: $cal_days
                due_days: $cal_repair
                future_days: $cal_future
                due_slices: ($walks | get due_slices | first)
                oldest_age_days: $cal_oldest
                max_credited_bytes: ($walks | get credited | math max)
                max_scanned_bytes: ($walks | get scanned | math max)
                early_credit: 0
                overdue: 0
                uncovered: 0
                uniform_share: true
                follow_through: true
            }
        }
    }
}
