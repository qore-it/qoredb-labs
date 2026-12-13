# Independent Ingress 021 checks shared by the model and its controls.
use std assert

export const LIMIT_NS = 13896
export const GRAPH_PROBE = 250
export const ARMS = ["Serial" "Joined" "Log" "Local" "Known" "Resident"]
export const MODES = ["Pipeline" "Mixed" "Turn"]
export const SIZES = [4 8 16 32]
export const PARTS = [1 5 25]
export const FLIGHTS = [0 250 1000 5000]

export def sha-file [file:path] { open --raw $file | hash sha256 }

def width-log [k:int] {
    match $k { 4 => 2, 8 => 3, 16 => 4, 32 => 5 }
}

# The release price formula of ingress-paths/ingress-ledger, recomputed here.
def expect-graph [k:int parts:int skew:int arm:string] {
    let chunk = 100000 // ($k * $parts)
    let update = (($chunk + 1) // 2) + 32
    let gap = [($update - $chunk) 0] | math max
    let last = $parts * $chunk + $update + ([$skew (($parts - 1) * $gap)] | math max)
    let tree = $last + 128 * (1 + (width-log $k))
    let fixed = 160 + (match $arm {
        "Resident" => 192
        "Serial" => ([50000 $tree] | math max)
        _ => $tree
    })
    let slope = if $arm == "Joined" { 3 } else { 1 }
    let limit = if $fixed > $LIMIT_NS { null } else { ($LIMIT_NS - $fixed) // $slope }
    let work = $k * ($parts * $update + 128) + ($k - 1) * 128
    let charge = match $arm {
        "Resident" => [0 0 0]
        "Serial" => [50000 $work $work]
        "Known" => [0 $work $work]
        _ => [$work $work $work]
    }
    {
        chunk: $chunk update: $update tree: $tree fixed: $fixed slope: $slope
        limit: $limit times: ($FLIGHTS | each {|f| $fixed + $f * $slope})
        work: $work charge: $charge
    }
}

def choices [nodes:list w:record] {
    let ids = $w.support | each {|entry|$entry.0}
    assert (($ids | sort | uniq) == $ids) "unordered or repeated witness support"
    $w.support | reduce -f {} {|e, acc|
        let node = $nodes | get $e.0
        let base = if $e.1 == null {
            assert (($node.paths | length) == 0) "witness invents a source"
            0
        } else {
            $node.paths | get $e.1 | each {|q| $acc | get ($q | into string)} | math max
        }
        $acc | upsert ($e.0 | into string) ($base + $node.ns + $node.flights * $w.propagation_ns)
    }
}

# Replay a release witness from its support list; no forward state is reused.
def prove [nodes:list w:record omitted:any = null] {
    let last = ($nodes | length) - 1
    if $omitted == null {
        assert (($w.support | length) == ($nodes | length)) "short witness support"
        assert (($w.support | enumerate | all {|e| $e.item.0 == $e.index})) "witness skips a node"
    } else {
        assert (($w.support | where {|e| $e.0 == $omitted} | is-empty)) "witness uses the omitted node"
    }
    let at = (choices $nodes $w)
    assert (($at | get ($last | into string)) == $w.end_ns) "witness finishes elsewhere"
    mut previous = -1
    mut cost = 0
    for id in $w.critical {
        assert ($id <= $last) "critical action out of range"
        let node = $nodes | get $id
        let choice = (($w.support | where {|e| $e.0 == $id} | get 0) | get 1)
        let linked = if $previous == -1 {
            $choice == null
        } else {
            $choice != null and ($node.paths | get $choice | any {|q| $q == $previous})
        }
        assert $linked $"unlinked critical action ($id)"
        $cost = $cost + $node.ns + $node.flights * $w.propagation_ns
        assert (($at | get ($id | into string)) == $cost) $"non-critical chain ($id)"
        $previous = $id
    }
    assert ($cost == $w.end_ns and ($w.critical | last) == $last) "wrong release end"
}

def mandatory [nodes:list k:int] {
    let folds = (["I" "A" "B"] | each {|role|
        let ids = ($nodes | enumerate | where {|e| ($e.item.name | str starts-with $"($role).fold.")} | get index)
        if not ($ids | is-empty) {
            assert (($ids | length) == ($k - 1)) $"wrong ($role) reduction tree"
        }
        if ($ids | is-empty) { null } else { $ids | last }
    } | compact)
    let gates = ($nodes | enumerate | where {|e|
        let name = $e.item.name
        [
            ($name | str ends-with ".sealed")
            ($name | str ends-with ".pinned")
            ($name | str ends-with ".permit")
            ($name | str ends-with ".compare")
            ($name in ["serial-issuer" "prebound"])
        ] | any {|ok| $ok}
    } | get index)
    ($gates | append $folds | sort)
}

# Verify one release proof file: grid, structure, witnesses, bypass and prices.
def graph-one [i:int row:record dir:path] {
    let blob = (open --raw ($dir | path join $"($i).json"))
    assert (($blob | hash sha256) == $row.proof_sha256) $"graph ($i) digest"
    let parsed = ($blob | from json)
    assert (($parsed | length) == 3) $"graph ($i) shape"
    let p = $parsed.0
    let report = $parsed.1
    let bypass = $parsed.2
    let k = ($SIZES | get ($i // 36))
    let parts = ($PARTS | get (($i // 12) mod 3))
    let skew = 1000 * (($i // 6) mod 2)
    let arm = ($ARMS | get ($i mod 6))
    assert ($row.id == $i and $row.k == $k and $row.pieces == $parts
        and $row.skew == $skew and $row.arm == $arm) $"graph ($i) grid"
    let nodes = $p.nodes
    let count = ($nodes | length)
    assert ($count == $row.nodes and $count >= 2 and $count <= 8192) $"graph ($i) size"
    assert (($p.schema == "qoredb-goals/gate-space/v1") and ($p.task.task == "qoredb.multi-pb")
        and ($p.task.failure_family == "streamed-owner-coverage")
        and ($p.limit_ns == $LIMIT_NS) and ($p.probe_ns == $GRAPH_PROBE)
        and (($p.disabled | is-empty))) $"graph ($i) plan header"
    assert (($nodes | last | get name) == "eligible") $"graph ($i) sink"
    assert (($nodes | where {|n| ($n.paths | length) > 1}) | is-empty) $"graph ($i) alternative step"
    assert (($nodes | where {|n| $n.ns > 100000 or $n.flights > 1}) | is-empty) $"graph ($i) price shape"
    assert (($nodes | enumerate | where {|e|
        ($e.item.paths | flatten | where {|q| $q >= $e.index} | length) > 0
    }) | is-empty) $"graph ($i) noncausal edge"
    let referenced = ($nodes | each {|n| $n.paths | flatten} | flatten | sort | uniq)
    assert ($referenced == (0..($count - 2) | each {|x| $x})) $"graph ($i) disconnected node"
    let required = (mandatory $nodes $k)
    let streams = match $arm { "Resident" => 0, "Known" | "Serial" => 2, _ => 3 }
    let facts = if $arm == "Resident" { 5 } else { $streams * $k + 5 }
    assert ($required == ($p.required | sort) and ($required | length) == $row.facts
        and $row.facts == $facts) $"graph ($i) mandatory evidence"
    assert (($p | to json -r | hash sha256) == $row.plan_sha256) $"graph ($i) plan digest"
    assert (($report.schema == "qoredb-goals/gate-space-report/v1")
        and ($report.plan_sha256 == $row.plan_sha256) and ($report.limit_ns == $LIMIT_NS)
        and ($report.qualification_evidence == false) and ($report.unbounded == false)
        and ($report.bypass == null)) $"graph ($i) report header"
    let expect = (expect-graph $k $parts $skew $arm)
    assert ($row.limit == $expect.limit and $row.times == $expect.times
        and $row.active_ns == $expect.charge) $"graph ($i) service formula"
    assert ($report.probe.propagation_ns == $GRAPH_PROBE and $report.probe.end_ns == $expect.times.1) $"graph ($i) probe price"
    let best = $report.best
    assert (($best == null) == ($expect.limit == null)) $"graph ($i) optimum absence"
    if $best != null {
        assert ($best.propagation_ns == $expect.limit) $"graph ($i) optimum price"
        assert ($best.end_ns == $expect.fixed + $expect.slope * $expect.limit) $"graph ($i) optimum end"
        prove $nodes $best
    }
    let miss = $report.miss
    let miss_ns = if $expect.limit == null { 0 } else { $expect.limit + 1 }
    assert ($miss != null and $miss.propagation_ns == $miss_ns
        and $miss.end_ns == $expect.fixed + $expect.slope * $miss_ns) $"graph ($i) miss price"
    prove $nodes $miss
    prove $nodes $report.probe
    let sink = $nodes | get ($count - 1)
    assert (($sink.paths | length) == 1 and ($sink.paths | get 0 | length) == 2) $"graph ($i) sink inputs"
    assert (($p.required | any {|q| $q == $row.omitted})
        and $bypass.omitted == $row.omitted and $bypass.path.propagation_ns == 0) $"graph ($i) bypass challenge"
    let side = $sink.paths.0.0
    let cut = ($nodes | update ($count - 1) {|n| $n | update paths {|ps| $ps | append [[$side]]}})
    assert (($cut | get ($count - 1) | get paths | length) == 2) $"graph ($i) bypass route"
    prove $cut $bypass.path $row.omitted
    {
        id: $i nodes: $count facts: ($required | length) witnesses: (2 + (if $best == null { 0 } else { 1 }))
    }
}

export def graph-checks [rows:list dir:path] {
    assert (($rows | length) == 144) "graph count"
    let checks = ($rows | enumerate | par-each {|e| graph-one $e.index $e.item $dir})
    {
        rows: ($checks | length)
        nodes: ($checks | get nodes | math sum)
        witnesses: ($checks | get witnesses | math sum)
        bypasses: ($checks | length)
    }
}

def case-of [i:int mix:record] {
    let pos = if $i < 48 { $i } else { $i - 48 }
    let id = 4 * $pos + 2
    let small = if $i < 48 { $mix.profile.mixes | get ($pos // 16) | get 0 } else { 400 * (1 + $pos // 16) }
    let bulk = if $i < 48 { $mix.profile.mixes | get ($pos // 16) | get 1 } else { 10 - $small // 200 }
    {
        id: $id arm: "State" small: $small bulk: $bulk
        burst: ((($id // 32) mod 2) == 1) hot: ((($id // 16) mod 2) == 1)
        joint: ((($id // 8) mod 2) == 1) private: ((($id // 4) mod 2) == 1)
    }
}

# Boundaries and their calendars, recomputed against graph prices and prior mix.
export def boundary-checks [b:record graphs:record mix:record dir:path] {
    assert (($b.schema == "qoredb-ingress/boundary/v1") and ($b.qualification_evidence == false)
        and ($b.modes == $MODES) and (($b.rows | length) == 112)) "boundary header"
    let prices = ($SIZES | each {|k|
        $graphs.rows | where k == $k | each {|r| $r.times} | flatten | uniq | sort
    })
    assert (($prices | each {|p| ($p | length)}) | all {|n| $n > 0}) "empty price set"
    let audits = ($b.rows | enumerate | each {|e|
        let i = $e.index
        let r = $e.item
        let want_id = if $i < 48 {4 * $i + 2} else {4 * ($i - 48) + 2}
        assert ($r.case == $i and $r.id == $want_id) $"boundary ($i) mapping"
        assert ((($r.widths | get k) == $SIZES) and (($r.widths | length) == 4)) $"boundary ($i) widths"
        let width_audit = ($r.widths | enumerate | each {|w|
            let limits = $w.item.limit
            assert (($limits | length) == 3 and ($limits | get 0) >= ($limits | get 1)
                and ($limits | get 1) >= ($limits | get 2) and ($limits | get 0) <= 10000000) $"boundary ($i) limits"
            let fill = $w.item.fill
            let ns_list = ($fill | each {|f| $f.0})
            assert (($ns_list == ($prices | get $w.index)) and ($ns_list == ($ns_list | sort))) $"boundary ($i) fill prices"
            {k: $w.item.k limits: $limits fills: ($fill | length) hits: ($fill | where {|f| $f.1 != null} | length) zeros: ($limits | where {|x| $x == 0} | length)}
        })
        let cert = (open --raw ($dir | path join $"($i).json"))
        assert (($cert | hash sha256) == $r.proof_sha256) $"calendar ($i) digest"
        let parsed = ($cert | from json)
        assert (($parsed | length) == 2) $"calendar ($i) shape"
        let cal = $parsed.0
        let family = if $i < 48 { "primary" } else { "fresh" }
        let case = (case-of $i $mix)
        let prior = $mix | get $family | get timing | get rows | get $case.id
        assert (($prior.id == $case.id) and ($prior.case == ($case | reject id)) and
            (($cal | to json -r | hash sha256) == $prior.plan_sha256)) $"calendar ($i) prior"
        assert (($cal.schema == "qoredb-goals/envelope/v1") and ($cal.task == $mix.profile.task)
            and ($cal.reserve_percent == 20)
            and ($cal.frame_ns == 10000000) and ($cal.probe_ns == 32000)
            and ($cal.hold_bytes == 1000000)
            and (($cal.lanes | get 0 | length) == $case.small)
            and (($cal.lanes | get 1 | length) == $case.bulk)) $"calendar ($i) plan"
        let certs = $parsed.1
        assert (($certs | length) == 4) $"calendar ($i) widths"
        $certs | enumerate | each {|w|
            assert (($w.item | length) == 3) $"calendar ($i) modes"
            $w.item | enumerate | each {|m|
                let limit = $width_audit | get $w.index | get limits | get $m.index
                let path = $m.item
                assert (($path == null) == ($limit == 0)) $"calendar ($i) absent schedule"
                if $path != null {
                    assert ($path.step_ns == 32000 and ($path.end_ns | describe) == "int"
                        and ($path.peak_bytes | describe) == "int") $"calendar ($i) schedule price"
                }
            }
        }
        {zeros: ($width_audit | get zeros | math sum) fills: ($width_audit | get fills | math sum)
         hits: ($width_audit | get hits | math sum)
         max_limit: ($width_audit | each {|w| $w.limits | math max} | math max)}
    })
    let fill_bad = ($b.rows | each {|r|
        $r.widths | each {|w|
            let l0 = $w.limit | get 0
            $w.fill | each {|f|
                let hit = $f.1
                (($f | length) == 2) and ($f.0 <= 1000000) and (
                    if $hit == null { true } else {
                        ($f.0 <= $l0) and (($hit | str length) == 64) and ($hit =~ '^[0-9a-f]{64}$')
                    }
                )
            }
        } | flatten
    } | flatten | where {|ok| not $ok} | length)
    assert ($fill_bad == 0) "boundary causal fill"
    let zeros = ($audits | get zeros | math sum)
    let fills = ($audits | get fills | math sum)
    let hits = ($audits | get hits | math sum)
    {
        rows: ($audits | length)
        widths: 4
        modes: 3
        limits: (($audits | length) * 12)
        zeros: $zeros
        positive_limits: (($audits | length) * 12 - $zeros)
        fill_points: $fills
        fill_hits: $hits
        fill_misses: ($fills - $hits)
        max_limit: ($audits | get max_limit | math max)
        boundary_checks: (($audits | length) * 12)
        reverse_calls: (2 * (($audits | length) * 12 - $zeros) + $zeros)
        causal_checks: $fills
    }
}

# Rebuild the 384 storage supply rows from the complete Array8/Uniform ledger lines.
export def supply-rows [ledger:path mix:record] {
    let lines = (open --raw $ledger | lines | where {|l|
        ($l | str contains '"Array8"') and ($l | str contains '"Uniform"')
    })
    let records = ($lines | each {|l| $l | from json})
    let selected = ($records | where {|r| ($r.id mod 4) == 2})
    assert (($selected | length) == 192) "incomplete Array8 supply lines"
    let rows = ($selected | each {|r|
        assert (($r.layout == "Array8") and ($r.demand == "Uniform")
            and ($r.id < 192) and (($r.samples | length) >= 4)) "wrong deployment"
        let bulk = $mix.primary.timing.rows | get $r.id | get case | get bulk
        [0 3] | each {|index|
            let s = $r.samples | get $index
            let source = ($s.source | math max)
            let io = $s.read + $s.write
            {
                id: $r.id pb: $r.pb slow: $r.slow bulk: $bulk
                shape: (if $index == 0 { "Raw" } else { "Blend" })
                extra: ($SIZES | each {|k| 2 * (2 * $k - 1) * 64 * 100 * $bulk})
                allowed: ($SIZES | each {|k|
                    let add = 2 * (2 * $k - 1) * 64 * 100 * $bulk
                    [
                        ($s.blockers == 0)
                        ($io + 2 * $add <= 4000000000 * $r.pb)
                        ($source + $add <= 1280000000 * $r.pb)
                        ($s.target + $add <= 1920000000 * $r.pb)
                    ] | all {|ok| $ok}
                })
            }
        }
    } | flatten)
    assert (($rows | length) == 384) "incomplete storage supply"
    let expected_keys = [
        "p10_Blend_100" "p10_Blend_25" "p10_Raw_100" "p10_Raw_25"
        "p2_Blend_100" "p2_Blend_25" "p2_Raw_100" "p2_Raw_25"
    ]
    assert ((($rows | each {|s| $"p($s.pb)_($s.shape)_($s.slow)"} | uniq | sort) == $expected_keys)) "storage deployment keys"
    let combos = ($rows | group-by id --to-table | each {|g|
        assert (($g.items | length) == 8) "storage repeats"
        assert ((($g.items | get pb | uniq | sort) == [2 10])
            and (($g.items | get slow | uniq | sort) == [25 100])) "storage deployment"
        let keys = ($g.items | each {|s| $"($s.pb)_($s.slow)_($s.shape)"} | uniq)
        assert (($keys | length) == 8) "storage combination"
        ($keys | length)
    } | math sum)
    assert ($combos == 384) "storage combinations"
    $rows
}

def at-least [ns:int] { $in | skip while {|x| $x < $ns} | length }

def tally [entries:list] {
    $entries | group-by | transpose key items | each {|g| {ns: ($g.key | into int) n: ($g.items | length)}}
}

def tally-at [table:list ns:int] { ($table | where {|r| $r.ns == $ns} | get 0.n?) | default 0 }

def fill-online [b:record case:int idx:int] {
    $b.rows | get $case | get widths | get $idx | get fill
    | where {|f| $f.1 != null} | each {|f| $f.0}
}

# Recompute all 576 flight rows, the prior frame and storage joins.
export def join-checks [b:record graphs:record prices:record supplies:list] {
    assert (($prices.schema == "qoredb-ingress/prices/v1") and ($prices.qualification_evidence == false)
        and ($prices.critical_ns == $LIMIT_NS) and ($prices.order == ["Pipeline" "Mixed" "Turn" "Fill"])
        and ($prices.graphs == 144) and (($prices.rows | length) == 576)
        and (($prices.storage.rows | length) == 384)) "prices header"
    assert ($prices.storage.rows == $supplies) "storage supply drift"
    let bounds = ($b.rows | each {|r| {id: $r.id limits: ($r.widths | each {|w| $w.limit})}})
    let primary = (0..47 | each {|c| $bounds | get $c | get limits})
    let fresh = (48..111 | each {|c| $bounds | get $c | get limits})
    let group_keys = ($supplies | each {|s| $"p($s.pb)_($s.shape)_($s.slow)"} | uniq | sort)
    assert ($group_keys == [
        "p10_Blend_100" "p10_Blend_25" "p10_Raw_100" "p10_Raw_25"
        "p2_Blend_100" "p2_Blend_25" "p2_Raw_100" "p2_Raw_25"
    ]) "storage join keys"
    let groups = ($group_keys | each {|key|
        let items = ($supplies | where {|s| $"p($s.pb)_($s.shape)_($s.slow)" == $key})
        let per = (0..3 | each {|idx|
            let cases = ($items | where {|s| $s.allowed | get $idx} | get id | each {|id| $id // 4})
            let hits = ($cases | each {|c| fill-online $b $c $idx} | flatten)
            {
                n: ($cases | length)
                l0: ($cases | each {|c| $bounds | get $c | get limits | get $idx | get 0} | sort)
                l1: ($cases | each {|c| $bounds | get $c | get limits | get $idx | get 1} | sort)
                l2: ($cases | each {|c| $bounds | get $c | get limits | get $idx | get 2} | sort)
                on: (tally $hits)
            }
        })
        {key: $key per: $per}
    })
    let p_hits = (0..3 | each {|idx| (0..47 | each {|c| fill-online $b $c $idx} | flatten)})
    let f_hits = (0..3 | each {|idx| (48..111 | each {|c| fill-online $b $c $idx} | flatten)})
    let plists = (0..3 | each {|idx|
        {l0: ($primary | each {|l| $l | get $idx | get 0} | sort)
         l1: ($primary | each {|l| $l | get $idx | get 1} | sort)
         l2: ($primary | each {|l| $l | get $idx | get 2} | sort)
         on: (tally ($p_hits | get $idx))}
    })
    let flists = (0..3 | each {|idx|
        {l0: ($fresh | each {|l| $l | get $idx | get 0} | sort)
         l1: ($fresh | each {|l| $l | get $idx | get 1} | sort)
         l2: ($fresh | each {|l| $l | get $idx | get 2} | sort)
         on: (tally ($f_hits | get $idx))}
    })
    let locals = ($graphs.rows | where {|g| $g.arm == "Local"})
    let expected = ($graphs.rows | each {|g|
        let idx = (match $g.k { 4 => 0, 8 => 1, 16 => 2, 32 => 3 })
        let local = ($locals | where {|l| $l.id == (($g.id // 6) * 6 + 3)} | get 0)
        (0..3 | each {|flight|
            let ns = $g.times | get $flight
            let earlier = match $g.arm {
                "Known" => (($local.times | get 0) - 160)
                "Resident" => ($local.times | get $flight)
                _ => 0
            }
            let prior_frame = if $earlier == 0 {0} else { ($earlier * 45 + 3) // 4 }
            assert ($prior_frame <= 10000000) $"row ($g.id) prior frame"
            let p = $plists | get $idx
            let f = $flists | get $idx
            let pl = [($p.l0 | at-least $ns) ($p.l1 | at-least $ns) ($p.l2 | at-least $ns)]
            let fl = [($f.l0 | at-least $ns) ($f.l1 | at-least $ns) ($f.l2 | at-least $ns)]
            let p_on = (tally-at $p.on $ns)
            let f_on = (tally-at $f.on $ns)
            let storage = ($groups | each {|grp|
                let per = $grp.per | get $idx
                let counts = [($per.l0 | at-least $ns) ($per.l1 | at-least $ns) ($per.l2 | at-least $ns)]
                {key: $grp.key value: {n: $per.n, count: [$counts.0 $counts.1 $counts.2 (tally-at $per.on $ns)]}}
            } | transpose -ird)
            {
                id: $g.id arm: $g.arm k: $g.k pieces: $g.pieces skew: $g.skew
                flight: ($FLIGHTS | get $flight) ns: $ns max_flight: $g.limit
                scratch_bytes: (($g.k - 1) * 384) held_extra: 192
                source_summary_bytes: ((2 * $g.k - 1) * 64) wire_body_bytes: 200000
                proof_messages: (if $g.arm in ["Joined" "Resident"] {4} else {2})
                prior_frame_ns: $prior_frame
                cache_bytes: (if $g.arm == "Resident" {1800000} else {0})
                active_ns: $g.active_ns
                primary: {n: 48, count: [$pl.0 $pl.1 $pl.2 $p_on]}
                fresh: {n: 64, count: [$fl.0 $fl.1 $fl.2 $f_on]}
                storage: $storage
            }
        })
    } | flatten)
    assert (($expected | length) == 576) "join count"
    let mismatched = ($expected | enumerate | where {|e|
        let actual = $prices.rows | get $e.index
        ($e.item != $actual)
    } | length)
    assert ($mismatched == 0) $"($mismatched) joined rows differ"
    let totals = ($expected | each {|r| {p: $r.primary.count f: $r.fresh.count}})
    {
        rows: ($expected | length)
        primary: (0..3 | each {|i| $totals | each {|t| $t.p | get $i} | math sum})
        fresh: (0..3 | each {|i| $totals | each {|t| $t.f | get $i} | math sum})
        storage_groups: ($groups | length)
        storage_rows: ($supplies | length)
        storage_n: ($groups | each {|g| $g.per | each {|p| $p.n} | math sum})
        prior_frame_max: ($expected | get prior_frame_ns | math max)
        cache_bytes: ($expected | get cache_bytes | math max)
        scratch_bytes: ($SIZES | each {|k| ($k - 1) * 384})
        summary_bytes: ($SIZES | each {|k| (2 * $k - 1) * 64})
    }
}
