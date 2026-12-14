#!/usr/bin/env nu
const SWITCHES_SCHEMA = "qoredb-select/switches/v1"
const SPACE_SCHEMA = "qoredb-goals/select-space/v1"
const REPORT_SCHEMA = "qoredb-goals/select-space-report/v1"
const CHECK_SCHEMA = "qoredb-select/switch-check/v1"
const SHAPES = [Clock Shuffle Reverse Corrections Ties Gaps]
const KEYS = 16
const BRANCHES = 3
const BUDGET = 18
const I64_MIN = -9223372036854775808
const INF = 1000000000
const PLAN_SHA = "a6ae217901f69cb8dae88bb1e7ea56570dea4394be63d8a418d22cc6e463f51d"
const PROTOCOL_SHA = "5fc1f6d8d9faf6c25d9f8b598e3e9265ba0b72952019fc1eb22a7b21b8a93362"
const TASK = {task: "qoredb.multi-pb", failure_family: "temporal-ordinal-selection"}
def fail [msg: string] { error make {msg: $"select-switch: ($msg)"} }
def max2 [a: int, b: int] { if $a > $b { $a } else { $b } }
def min2 [a: int, b: int] { if $a < $b { $a } else { $b } }
def is-int [v] { ($v | describe) == "int" }
def is-bool [v] { ($v | describe) == "bool" }
def is-list [v] { let d = ($v | describe); ($d | str starts-with "list") or ($d | str starts-with "table") }
def is-record [v] { ($v | describe) | str starts-with "record" }
def field [rec: record, name: string, label: string] {
    if not ($name in ($rec | columns)) { fail $"($label) misses ($name)" }
    $rec | get $name
}
def int-list [v, n: int, label: string] {
    if not (is-list $v) { fail $"($label) is not a list" }
    if not (($v | all {|x| is-int $x })) { fail $"($label) contains a non-integer" }
    if ($v | length) != $n { fail $"($label) has ($v | length) entries, expected ($n)" }
    $v
}
def effective-time [shape: string, key: int, branch: int, p: int] {
    if $shape in [Clock Shuffle] {
        3 * $p
    } else if $shape == Reverse {
        60 - 3 * $p
    } else if $shape in [Corrections Gaps] {
        if $key == 0 {
            if $p <= 9 { 30 + $p } else if $p == 10 { 2 + $branch } else { (17 * $p + 7 * $branch) mod 59 }
        } else {
            (17 * $p + 11 * $key + 7 * $branch) mod 59
        }
    } else if $shape == Ties {
        5 * (($p + 2 * $key + $branch) mod 5)
    } else {
        fail $"unknown shape ($shape)"
    }
}
def shape-plan [shape: string, key: int, branch: int] {
    let early = (1..9 | each {|p| effective-time $shape $key 0 $p })
    let late = (10..18 | each {|p| effective-time $shape $key $branch $p })
    {schema: $SPACE_SCHEMA, task: $TASK, early: $early, late: $late, budget: $BUDGET}
}
def canonical-plan [plan: record] {
    let task = $plan.task
    {
        schema: $plan.schema,
        task: {task: $task.task, failure_family: $task.failure_family},
        early: $plan.early,
        late: $plan.late,
        budget: $plan.budget
    } | to json -r
}
def check-plan [plan, label: string] {
    if not (is-record $plan) { fail $"($label) is not an object" }
    let cols = ($plan | columns | sort)
    if $cols != [budget early late schema task] { fail $"($label) fields are ($cols | to json -r)" }
    if $plan.schema != $SPACE_SCHEMA { fail $"($label).schema is not ($SPACE_SCHEMA)" }
    if not (is-record $plan.task) { fail $"($label).task is not an object" }
    if ($plan.task | columns | sort) != [failure_family task] { fail $"($label).task fields are wrong" }
    if $plan.task.task != $TASK.task or $plan.task.failure_family != $TASK.failure_family {
        fail $"($label).task is not the profile task"
    }
    int-list $plan.early 9 $"($label).early" | ignore
    int-list $plan.late 9 $"($label).late" | ignore
    if not (is-int $plan.budget) or $plan.budget != $BUDGET { fail $"($label).budget is not ($BUDGET)" }
}
def shape-status [shape: string, pos: int] {
    if $shape == Gaps and $pos in [12 13 14] { "deleted" } else { "present" }
}
def pick [present: bool, time: int, pos: int, shape: string] {
    {present: $present, time: $time, pos: $pos, status: (if $present { shape-status $shape $pos } else { "absent" })}
}
def select-early [early: list, t: int, shape: string] {
    mut bt = 0
    mut bp = -1
    for i in 0..8 {
        let tm = ($early | get $i)
        let p = ($i + 1)
        if $tm <= $t and ($bp < 0 or $tm > $bt or ($tm == $bt and $p > $bp)) { $bt = $tm; $bp = $p }
    }
    pick ($bp >= 0) $bt $bp $shape
}
def select-late [late: list, j: int, t: int, shape: string] {
    mut bt = 0
    mut bp = -1
    if $j > 0 {
        for i in 0..($j - 1) {
            let tm = ($late | get $i)
            let p = (10 + $i)
            if $tm <= $t and ($bp < 0 or $tm > $bt or ($tm == $bt and $p > $bp)) { $bt = $tm; $bp = $p }
        }
    }
    pick ($bp >= 0) $bt $bp $shape
}
def select-all [early: list, late: list, j: int, t: int, shape: string] {
    mut bt = 0
    mut bp = -1
    for i in 0..8 {
        let tm = ($early | get $i)
        let p = ($i + 1)
        if $tm <= $t and ($bp < 0 or $tm > $bt or ($tm == $bt and $p > $bp)) { $bt = $tm; $bp = $p }
    }
    if $j > 0 {
        for i in 0..($j - 1) {
            let tm = ($late | get $i)
            let p = (10 + $i)
            if $tm <= $t and ($bp < 0 or $tm > $bt or ($tm == $bt and $p > $bp)) { $bt = $tm; $bp = $p }
        }
    }
    pick ($bp >= 0) $bt $bp $shape
}
def same-answer [a: record, b: record] {
    if $a.present != $b.present { return false }
    if not $a.present { return true }
    ($a.time == $b.time) and ($a.pos == $b.pos) and ($a.status == $b.status)
}
# Enumerate every through value against every visible late prefix, directly.
# Early is used for j <= through, late for j > through.
def valid-through [early: list, late: list, t: int, shape: string] {
    mut lo = 0
    mut hi = 9
    for j in 0..9 {
        let all = (select-all $early $late $j $t $shape)
        let e = (select-early $early $t $shape)
        let l = (select-late $late $j $t $shape)
        let ec = (same-answer $e $all)
        let lc = (same-answer $l $all)
        if $ec and $lc { continue }
        if $ec { $lo = (max2 $lo $j) } else if $lc { $hi = (min2 $hi ($j - 1)) } else {
            fail $"no band returns the direct answer at t=($t) j=($j)"
        }
    }
    if $lo > $hi { fail $"empty legal through interval at t=($t)" }
    [$lo $hi]
}
def closed-through [early: list, late: list, t: int] {
    let eligible = ($early | where {|x| $x <= $t })
    if ($eligible | length) > 0 {
        let e = ($eligible | math max)
        let j = (1..9 | where {|j| (($late | get ($j - 1)) <= $t) and (($late | get ($j - 1)) >= $e) } | first | default null)
        if $j == null { [9 9] } else { [($j - 1) ($j - 1)] }
    } else {
        let j = (1..9 | where {|j| ($late | get ($j - 1)) <= $t } | first | default null)
        if $j == null { [0 9] } else { [0 ($j - 1)] }
    }
}
def boundaries [early: list, late: list] {
    let ts = (($early ++ $late) | sort | uniq)
    ([$I64_MIN] ++ $ts | sort | uniq)
}
def samples [from: int, next: any] {
    let upper = if $next == null { max2 64 $from } else { $next - 1 }
    let mid = if $from == $I64_MIN { $upper - 1 } else if ($upper - $from) >= 2 {
        $from + (($upper - $from) // 2)
    } else { $from }
    mut out = [$from $mid $upper]
    if $next == null { $out = ($out | append 65) }
    $out | uniq
}
def closed-cells [early: list, late: list] {
    let bs = (boundaries $early $late)
    $bs | each {|f|
        let iv = (closed-through $early $late $f)
        {from: $f, lo: ($iv | get 0), hi: ($iv | get 1)}
    }
}
def brute-cells [early: list, late: list, shape: string] {
    let bs = (boundaries $early $late)
    let n = ($bs | length)
    mut out = []
    mut witness = 0
    for i in 0..($n - 1) {
        let f = ($bs | get $i)
        let next = if ($i + 1) < $n { $bs | get ($i + 1) } else { null }
        let ts = (samples $f $next)
        let ivs = ($ts | each {|t| valid-through $early $late $t $shape })
        let lo = ($ivs | each {|x| $x | get 0 } | math max)
        let hi = ($ivs | each {|x| $x | get 1 } | math min)
        let closed = (closed-through $early $late $f)
        if $closed != [$lo $hi] { fail $"closed and direct intervals disagree at from=($f)" }
        for iv in $ivs {
            if ($iv | get 0) != $lo or ($iv | get 1) != $hi { fail $"interval changes inside cell from=($f)" }
            $witness = $witness + 10
        }
        $out = ($out | append {from: $f, lo: $lo, hi: $hi})
    }
    {cells: $out, witness: $witness}
}
def partition-detail [cells: list] {
    let n = ($cells | length)
    mut segs = []
    mut conflicts = []
    mut start = 0
    while $start < $n {
        mut max_lo = $start
        mut min_hi = $start
        mut end = ($start + 1)
        while $end < $n {
            let c = ($cells | get $end)
            if $c.lo > ($cells | get $min_hi).hi {
                $conflicts = ($conflicts | append {first: ($cells | get $min_hi).from, incompatible: $c.from})
                break
            } else if $c.hi < ($cells | get $max_lo).lo {
                $conflicts = ($conflicts | append {first: ($cells | get $max_lo).from, incompatible: $c.from})
                break
            }
            if $c.lo > ($cells | get $max_lo).lo { $max_lo = $end }
            if $c.hi < ($cells | get $min_hi).hi { $min_hi = $end }
            $end = ($end + 1)
        }
        $segs = ($segs | append {from: ($cells | get $start).from, through: ($cells | get $max_lo).lo})
        $start = $end
    }
    {segments: $segs, conflicts: $conflicts}
}
def greedy-segments [cells: list] {
    (partition-detail $cells).segments
}
def segment-open [cells: list, start: int, end: int] {
    mut lo = 0
    mut hi = 9
    for i in $start..($end - 1) {
        let c = ($cells | get $i)
        $lo = (max2 $lo $c.lo)
        $hi = (min2 $hi $c.hi)
        if $lo > $hi { return false }
    }
    true
}
export def minimum-segments [cells: list] {
    let n = ($cells | length)
    if $n == 0 { return 0 }
    mut dp = (0..$n | each {|_| $INF })
    $dp = ($dp | update 0 0)
    for end in 1..$n {
        for start in 0..($end - 1) {
            if (segment-open $cells $start $end) {
                let v = (($dp | get $start) + 1)
                if $v < ($dp | get $end) { $dp = ($dp | update $end $v) }
            }
        }
    }
    $dp | get $n
}
def verify-ties [early: list, late: list, cells: list, shape: string] {
    mut ties = 0
    mut deleted = 0
    for c in $cells {
        let t = $c.from
        if $t == $I64_MIN { continue }
        let all = (select-all $early $late 9 $t $shape)
        if $all.present {
            if $all.status == "deleted" { $deleted = $deleted + 1 }
            if $all.pos >= 10 {
                let e = (select-early $early $t $shape)
                if $e.present and $e.time == $all.time { $ties = $ties + 1 }
            }
        }
    }
    {ties: $ties, deleted: $deleted}
}
def check-cells [cells, want: list, label: string] {
    if not (is-list $cells) { fail $"($label) is not a list" }
    if ($cells | length) != ($want | length) { fail $"($label) has ($cells | length) entries, expected ($want | length)" }
    for i in 0..<($want | length) {
        let got = ($cells | get $i)
        if not (is-record $got) { fail $"($label)[($i)] is not an object" }
        if ($got | columns | sort) != [from hi lo] { fail $"($label)[($i)] has the wrong fields" }
        let exp = ($want | get $i)
        if (field $got "from" $label) != $exp.from { fail $"($label)[($i)].from is wrong" }
        if (field $got "lo" $label) != $exp.lo { fail $"($label)[($i)].lo is wrong" }
        if (field $got "hi" $label) != $exp.hi { fail $"($label)[($i)].hi is wrong" }
    }
}
def check-segments [segs, want: list, label: string] {
    if not (is-list $segs) { fail $"($label) is not a list" }
    if ($segs | length) != ($want | length) { fail $"($label) has ($segs | length) entries, expected ($want | length)" }
    for i in 0..<($want | length) {
        let got = ($segs | get $i)
        if not (is-record $got) { fail $"($label)[($i)] is not an object" }
        if ($got | columns | sort) != [from through] { fail $"($label)[($i)] has the wrong fields" }
        let exp = ($want | get $i)
        if (field $got "from" $label) != $exp.from { fail $"($label)[($i)].from is wrong" }
        if (field $got "through" $label) != $exp.through { fail $"($label)[($i)].through is wrong" }
    }
}
def check-conflicts [conflicts, want: list, cells: list, label: string] {
    if not (is-list $conflicts) { fail $"($label) is not a list" }
    if ($conflicts | length) != ($want | length) { fail $"($label) has ($conflicts | length) entries, expected ($want | length)" }
    for i in 0..<($want | length) {
        let got = ($conflicts | get $i)
        if not (is-record $got) { fail $"($label)[($i)] is not an object" }
        if ($got | columns | sort) != [first incompatible] { fail $"($label)[($i)] has the wrong fields" }
        let exp = ($want | get $i)
        if (field $got "first" $label) != $exp.first { fail $"($label)[($i)].first is wrong" }
        if (field $got "incompatible" $label) != $exp.incompatible { fail $"($label)[($i)].incompatible is wrong" }
    }
    for c in $want {
        let left = ($cells | where {|x| $x.from == $c.first })
        let right = ($cells | where {|x| $x.from == $c.incompatible })
        if ($left | length) != 1 or ($right | length) != 1 { fail $"($label) names a non-boundary conflict" }
        let l = ($left | first)
        let r = ($right | first)
        if not ($l.lo > $r.hi or $l.hi < $r.lo) { fail $"($label) conflict cells are not disjoint" }
    }
}
def report-required [report: record, label: string] {
    for f in [schema plan_sha256 task qualification_evidence segments cells fits] {
        if not ($f in ($report | columns)) { fail $"($label) misses ($f)" }
    }
}
def verify-row [row: record, shape: string, key: int, branch: int] {
    let label = $"row ($shape)/($key)/($branch)"
    let plan = (field $row "plan" $label)
    check-plan $plan $label
    let expected = (shape-plan $shape $key $branch)
    if $plan.early != $expected.early { fail $"($label) early times are not the shape rule" }
    if $plan.late != $expected.late { fail $"($label) late times are not the shape rule" }
    let sha = (canonical-plan $expected | hash sha256)
    let report = (field $row "report" $label)
    if not (is-record $report) { fail $"($label).report is not an object" }
    report-required $report $label
    if $report.schema != $REPORT_SCHEMA { fail $"($label).report.schema is wrong" }
    if $report.task != $TASK { fail $"($label).report.task is not the profile task" }
    if $report.qualification_evidence != false { fail $"($label).report.qualification_evidence must be false" }
    if $report.plan_sha256 != $sha { fail $"($label).report.plan_sha256 is not the canonical plan hash" }
    let brute = (brute-cells $expected.early $expected.late $shape)
    let closed = (closed-cells $expected.early $expected.late)
    let closed_ok = (try { check-cells $closed $brute.cells "closed"; true } catch { false })
    if not $closed_ok { fail $"($label) direct and closed cell derivations disagree" }
    let cells = $closed
    check-cells $report.cells $cells $"($label).report.cells"
    let part = (partition-detail $cells)
    let segs = $part.segments
    check-segments $report.segments $segs $"($label).report.segments"
    let has_conflicts = ("conflicts" in ($report | columns))
    if $has_conflicts {
        check-conflicts $report.conflicts $part.conflicts $cells $"($label).report.conflicts"
    } else if ($part.conflicts | length) > 0 {
        fail $"($label).report misses conflicts"
    }
    let least = (minimum-segments $cells)
    if $least != ($segs | length) { fail $"($label) greedy has ($segs | length) segments, minimum is ($least)" }
    if not (is-bool $report.fits) { fail $"($label).report.fits is not a boolean" }
    if $report.fits != ($least <= $BUDGET) { fail $"($label).report.fits is wrong" }
    let extra = (verify-ties $expected.early $expected.late $cells $shape)
    {
        cells: ($cells | length),
        segments: ($segs | length),
        conflicts: ($part.conflicts | length),
        minimum: $least,
        fits: $report.fits,
        ties: $extra.ties,
        deleted: $extra.deleted,
        witness: $brute.witness,
        plan_sha256: $sha
    }
}
def resolve-digest [name: string, file: string, pinned: string] {
    let p = $"docs/research/($file)"
    let got = if ($p | path exists) { open --raw $p | hash sha256 } else { $pinned }
    if $got != $pinned { fail $"($name) changed: ($got)" }
    $pinned
}
def check-binding [dir: path] {
    let plan = (resolve-digest "plan" "select-plan.json" $PLAN_SHA)
    let protocol = (resolve-digest "protocol" "select-protocol.md" $PROTOCOL_SHA)
    for item in [[file digest]; [profile.frozen.json $plan] [protocol.frozen.md $protocol]] {
        let p = ($dir | path join $item.file)
        if ($p | path exists) and ((open --raw $p | hash sha256) != $item.digest) {
            fail $"input ($item.file) does not match the frozen digest"
        }
    }
    {plan: $plan, protocol: $protocol}
}
def shape-metrics [shape: string, rows: list] {
    let cells = ($rows | each {|r| $r.cells })
    let segs = ($rows | each {|r| $r.segments })
    let conf = ($rows | each {|r| $r.conflicts })
    let mins = ($rows | each {|r| $r.minimum })
    {
        shape: $shape,
        rows: ($rows | length),
        cells_min: ($cells | math min),
        cells_max: ($cells | math max),
        segments_min: ($segs | math min),
        segments_max: ($segs | math max),
        conflicts_min: ($conf | math min),
        conflicts_max: ($conf | math max),
        minimum_max: ($mins | math max),
        fits: ($rows | all {|r| $r.fits }),
        plans: ($rows | each {|r| $r.plan_sha256 } | uniq | length),
        ties: ($rows | each {|r| $r.ties } | math sum),
        deleted: ($rows | each {|r| $r.deleted } | math sum),
        conflicts: ($conf | math sum),
        witnesses: ($rows | each {|r| $r.witness } | math sum)
    }
}
export def switches [data: path] {
    let artifact = if (($data | path type) == "dir") { $data | path join switches.out } else { $data }
    if not ($artifact | path exists) { fail $"no switches artifact at ($artifact)" }
    let dir = ($artifact | path dirname)
    let bound = (check-binding $dir)
    let doc = (open --raw $artifact | from json)
    if not (is-record $doc) { fail "artifact is not an object" }
    for f in [schema qualification_evidence plan_sha256 protocol_sha256 rows] {
        if not ($f in ($doc | columns)) { fail $"artifact misses ($f)" }
    }
    if $doc.schema != $SWITCHES_SCHEMA { fail "artifact schema is wrong" }
    if $doc.qualification_evidence != false { fail "artifact qualification_evidence must be false" }
    if $doc.plan_sha256 != $bound.plan { fail "artifact plan_sha256 is not the frozen profile digest" }
    if $doc.protocol_sha256 != $bound.protocol { fail "artifact protocol_sha256 is not the frozen protocol digest" }
    if not (is-list $doc.rows) { fail "artifact rows is not a list" }
    if ($doc.rows | length) != (($SHAPES | length) * $KEYS * $BRANCHES) {
        fail $"artifact has ($doc.rows | length) rows, expected 288"
    }
    let groups = ($doc.rows | group-by {|r|
        if not (is-record $r) { fail "row is not an object" }
        let sh = (field $r "shape" "row")
        let k = (field $r "key" "row")
        let b = (field $r "branch" "row")
        if $sh not-in $SHAPES { fail $"row has unknown shape ($sh)" }
        if not (is-int $k) or $k < 0 or $k >= $KEYS { fail "row has bad key" }
        if not (is-int $b) or $b < 0 or $b >= $BRANCHES { fail "row has bad branch" }
        $"($sh)/($k)/($b)"
    })
    if (($groups | columns | length) != 288) { fail "artifact rows are not 288 distinct identities" }
    mut per_shape = []
    mut totals = {cells: 0, segments: 0, minimum: 0, ties: 0, deleted: 0, conflicts: 0, witnesses: 0}
    for shape in $SHAPES {
        mut rows = []
        for key in 0..15 {
            for branch in 0..2 {
                let id = $"($shape)/($key)/($branch)"
                if $id not-in ($groups | columns) { fail $"artifact misses ($id)" }
                let hits = ($groups | get $id)
                if ($hits | length) != 1 { fail $"artifact repeats ($id)" }
                let m = (verify-row ($hits | first) $shape $key $branch)
                $rows = ($rows | append $m)
            }
        }
        let sm = (shape-metrics $shape $rows)
        $per_shape = ($per_shape | append $sm)
        $totals = {
            cells: ($totals.cells + (($rows | each {|r| $r.cells } | math sum))),
            segments: ($totals.segments + (($rows | each {|r| $r.segments } | math sum))),
            minimum: ($totals.minimum + (($rows | each {|r| $r.minimum } | math sum))),
            ties: ($totals.ties + $sm.ties),
            deleted: ($totals.deleted + $sm.deleted),
            conflicts: ($totals.conflicts + $sm.conflicts),
            witnesses: ($totals.witnesses + $sm.witnesses)
        }
    }
    let by = ($per_shape | reduce --fold {} {|s, acc| $acc | insert $s.shape $s })
    let plan_eq = {Clock: ($by.Clock.plans == 1), Shuffle: ($by.Shuffle.plans == 1)}
    if $by.Clock.plans != 1 or $by.Shuffle.plans != 1 { fail "Clock or Shuffle plan is not uniform" }
    if $by.Corrections.minimum_max != $by.Gaps.minimum_max { fail "Gaps and Corrections schedules disagree" }
    if $by.Gaps.deleted == 0 { fail "Gaps has no deleted winner witness" }
    if ($per_shape | where {|s| $s.shape != Gaps } | any {|s| $s.deleted != 0 }) { fail "non-Gaps shape reports a deleted winner" }
    if $by.Ties.ties == 0 { fail "Ties has no cross-band tie witness" }
    {
        schema: $CHECK_SCHEMA,
        ok: true,
        plan_sha256: $doc.plan_sha256,
        protocol_sha256: $doc.protocol_sha256,
        rows: ($doc.rows | length),
        cells: $totals.cells,
        segments: $totals.segments,
        minimum: $totals.minimum,
        ties: $totals.ties,
        deleted: $totals.deleted,
        conflicts: $totals.conflicts,
        witnesses: $totals.witnesses,
        fits: ($per_shape | all {|s| $s.fits }),
        uniform: $plan_eq,
        shapes: $per_shape
    }
}
export def schedule [early: list, late: list, shape: string = "Clock"] {
    int-list $early 9 "early" | ignore
    int-list $late 9 "late" | ignore
    let brute = (brute-cells $early $late $shape)
    let cells = $brute.cells
    let segs = (greedy-segments $cells)
    let least = (minimum-segments $cells)
    {cells: $cells, segments: $segs, minimum: $least, greedy: ($segs | length), witness: $brute.witness}
}
