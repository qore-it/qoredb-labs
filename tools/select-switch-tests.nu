#!/usr/bin/env nu
# Independent tests and mutation controls for the Select 024 switch verifier.
use std assert
use ./select-switch.nu [switches minimum-segments schedule]
const SHAPES = [Clock Shuffle Reverse Corrections Ties Gaps]
const TASK = {task: "qoredb.multi-pb", failure_family: "temporal-ordinal-selection"}
const BUDGET = 18
const I64_MIN = -9223372036854775808
const CLOCK_SHA = "4a42c4800015bbe4a08c8f65236d6f733e074da711b17f13da2e58b81846f2df"
const REVERSE_SHA = "9745374bd17acb8050637ca532f1a822210aadad4daba167953b6e5fddca2fad"
const CORRECTIONS_SHA = "b96c1987a6fbde0651f0fdadb1008173a5fad83745752bd73f1891ff232a768b"
const TIES_SHA = "3524e5d17e3c4add0b01d4fc3e71842a6f1a1043564f68760a971a2e1de34e93"
def fail [msg: string] { error make {msg: $"select-switch-tests: ($msg)"} }
def max2 [a: int, b: int] { if $a > $b { $a } else { $b } }
def min2 [a: int, b: int] { if $a < $b { $a } else { $b } }
def set-at [xs: list, idx: int, f: closure] {
    $xs | enumerate | each {|it| if $it.index == $idx { do $f $it.item } else { $it.item } }
}
def et [sh: string, k: int, p: int] {
    if $sh in [Clock Shuffle] { 3 * $p } else if $sh == Reverse { 60 - 3 * $p
    } else if $sh in [Corrections Gaps] { if $k == 0 { 30 + $p } else { (17 * $p + 11 * $k) mod 59 }
    } else { 5 * ((($p + 2 * $k) mod 5)) }
}
def lt [sh: string, k: int, b: int, p: int] {
    if $sh in [Clock Shuffle] { 3 * $p } else if $sh == Reverse { 60 - 3 * $p
    } else if $sh in [Corrections Gaps] { if $k == 0 and $p == 10 { 2 + $b } else { (17 * $p + 11 * $k + 7 * $b) mod 59 }
    } else { 5 * ((($p + 2 * $k + $b) mod 5)) }
}
def mk-plan [sh: string, k: int, b: int] {
    {
        schema: "qoredb-goals/select-space/v1",
        task: $TASK,
        early: (1..9 | each {|p| et $sh $k $p }),
        late: (10..18 | each {|p| lt $sh $k $b $p }),
        budget: 18
    }
}
def legal [early: list, late: list, t: int] {
    let e = ($early | where {|x| $x <= $t })
    if ($e | length) > 0 {
        let best = ($e | math max)
        let j = (1..9 | where {|j| (($late | get ($j - 1)) <= $t) and (($late | get ($j - 1)) >= $best) } | first | default null)
        if $j == null { [9 9] } else { [($j - 1) ($j - 1)] }
    } else {
        let j = (1..9 | where {|j| ($late | get ($j - 1)) <= $t } | first | default null)
        if $j == null { [0 9] } else { [0 ($j - 1)] }
    }
}
def mk-cells [early: list, late: list] {
    let ts = (($early ++ $late) | sort | uniq)
    (([-9223372036854775808] ++ $ts) | sort | uniq) | each {|f|
        let iv = (legal $early $late $f)
        {from: $f, lo: ($iv | get 0), hi: ($iv | get 1)}
    }
}
def mk-part [cells: list] {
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
def mk-segs [cells: list] { (mk-part $cells).segments }
def build-rows [] {
    $SHAPES | each {|sh|
        (0..15 | each {|k|
            (0..2 | each {|b|
                let plan = (mk-plan $sh $k $b)
                let cells = (mk-cells $plan.early $plan.late)
                let part = (mk-part $cells)
                let sha = ($plan | to json -r | hash sha256)
                {
                    shape: $sh, key: $k, branch: $b, plan: $plan,
                    report: {
                        schema: "qoredb-goals/select-space-report/v1",
                        plan_sha256: $sha,
                        task: $TASK,
                        qualification_evidence: false,
                        segments: $part.segments,
                        conflicts: $part.conflicts,
                        cells: $cells,
                        fits: (($part.segments | length) <= $BUDGET)
                    }
                }
            })
        } | flatten)
    } | flatten
}
def build-doc [rows: list] {
    {
        schema: "qoredb-select/switches/v1",
        qualification_evidence: false,
        plan_sha256: (open --raw docs/research/select-plan.json | hash sha256),
        protocol_sha256: (open --raw docs/research/select-protocol.md | hash sha256),
        rows: $rows
    }
}
def pick [present: bool, time: int, pos: int] {
    {present: $present, time: $time, pos: $pos}
}
def sel-early [early: list, t: int] {
    mut bt = 0
    mut bp = -1
    for i in 0..8 {
        let tm = ($early | get $i)
        let p = ($i + 1)
        if $tm <= $t and ($bp < 0 or $tm > $bt or ($tm == $bt and $p > $bp)) { $bt = $tm; $bp = $p }
    }
    pick ($bp >= 0) $bt $bp
}
def sel-late [late: list, j: int, t: int] {
    mut bt = 0
    mut bp = -1
    if $j > 0 {
        for i in 0..($j - 1) {
            let tm = ($late | get $i)
            let p = (10 + $i)
            if $tm <= $t and ($bp < 0 or $tm > $bt or ($tm == $bt and $p > $bp)) { $bt = $tm; $bp = $p }
        }
    }
    pick ($bp >= 0) $bt $bp
}
def sel-all [early: list, late: list, j: int, t: int] {
    let e = (sel-early $early $t)
    let l = (sel-late $late $j $t)
    if not $l.present { return $e }
    if not $e.present { return $l }
    if $l.time > $e.time { $l } else if $l.time < $e.time { $e } else if $l.pos > $e.pos { $l } else { $e }
}
def same [a: record, b: record] {
    if $a.present != $b.present { return false }
    if not $a.present { return true }
    ($a.time == $b.time) and ($a.pos == $b.pos)
}
def answers [early: list, late: list, t: int] {
    {all: (0..9 | each {|j| sel-all $early $late $j $t }),
     early: (sel-early $early $t),
     late: (0..9 | each {|j| sel-late $late $j $t })}
}
def valid-set [a: record] {
    mut lo = 9
    mut hi = 0
    mut seen = false
    for through in 0..9 {
        mut ok = true
        for j in 0..9 {
            let got = if $j <= $through { $a.early } else { $a.late | get $j }
            if not (same $got ($a.all | get $j)) { $ok = false }
        }
        if $ok {
            $seen = true
            $lo = (min2 $lo $through)
            $hi = (max2 $hi $through)
        }
    }
    if not $seen { fail "no legal through" }
    [$lo $hi]
}
# Exhaustive through enumeration: the producer-side independent control.
def brute-clear [early: list, late: list] {
    let bs = (([$I64_MIN] ++ (($early ++ $late) | sort | uniq)) | sort | uniq)
    $bs | each {|f|
        let vs = (valid-set (answers $early $late $f))
        {from: $f, lo: ($vs | get 0), hi: ($vs | get 1)}
    }
}
def local-ties [sh: string, early: list, late: list] {
    mut ties = 0
    mut deleted = 0
    for t in ($early ++ $late | sort | uniq) {
        let all = (sel-all $early $late 9 $t)
        if $all.present {
            if $sh == Gaps and $all.pos in [12 13 14] { $deleted = $deleted + 1 }
            if $all.pos >= 10 {
                let e = (sel-early $early $t)
                if $e.present and $e.time == $all.time { $ties = $ties + 1 }
            }
        }
    }
    {ties: $ties, deleted: $deleted}
}
def local-shape [sh: string, rows: list] {
    let rs = ($rows | where {|r| $r.shape == $sh })
    let cells = ($rs | each {|r| $r.report.cells | length })
    let segs = ($rs | each {|r| $r.report.segments | length })
    let conf = ($rs | each {|r| $r.report.conflicts | length })
    let mins = ($rs | each {|r| (minimum-segments $r.report.cells) })
    let td = ($rs | each {|r| local-ties $r.shape $r.plan.early $r.plan.late })
    {
        shape: $sh,
        rows: ($rs | length),
        cells_min: ($cells | math min), cells_max: ($cells | math max),
        segments_min: ($segs | math min), segments_max: ($segs | math max),
        conflicts_min: ($conf | math min), conflicts_max: ($conf | math max),
        conflicts: ($conf | math sum),
        minimum_max: ($mins | math max),
        plans: ($rs | each {|r| $r.report.plan_sha256 } | uniq | length),
        ties: ($td | each {|x| $x.ties } | math sum),
        deleted: ($td | each {|x| $x.deleted } | math sum)
    }
}
def mutate-row0 [doc: record, f: closure] {
    $doc | upsert rows (set-at $doc.rows 0 {|row| do $f $row })
}
def mutate-plan0 [doc: record, f: closure] {
    mutate-row0 $doc {|row| $row | upsert plan (do $f $row.plan) }
}
def mutate-report0 [doc: record, f: closure] {
    mutate-row0 $doc {|row| $row | upsert report (do $f $row.report) }
}
def verdict [doc: record, name: string, pilot:path] {
    let dir = ($pilot | path join "mutations")
    mkdir $dir
    let p = ($dir | path join $"($name).out")
    $doc | to json -r | save -f $p
    try { switches $p | ignore; "accept" } catch {|_| "reject" }
}
def open-range [cells: list, start: int, end: int] {
    mut lo = 0
    mut hi = 9
    for i in $start..($end - 1) {
        let c = ($cells | get $i)
        $lo = (max2 $lo $c.lo)
        $hi = (min2 $hi $c.hi)
    }
    $lo <= $hi
}
# Enumerate every contiguous partition and take the exact minimum.
def exhaustive-min [cells: list] {
    let n = ($cells | length)
    if $n == 0 { return 0 }
    let masks = (1 | bits shl ($n - 1))
    mut best = 99
    for mask in 0..<($masks) {
        mut cuts = [0]
        for i in 0..<($n - 1) {
            if (($mask | bits shr $i) | bits and 1) == 1 { $cuts = ($cuts | append ($i + 1)) }
        }
        $cuts = ($cuts | append $n)
        mut ok = true
        for s in 0..<(($cuts | length) - 1) {
            if not (open-range $cells ($cuts | get $s) ($cuts | get ($s + 1))) { $ok = false }
        }
        if $ok { $best = (min2 $best (($cuts | length) - 1)) }
    }
    $best
}
def exact-min [cells: list] {
    let n = ($cells | length)
    if $n == 0 { return 0 }
    mut dp = (0..$n | each {|_| 1000 })
    $dp = ($dp | update 0 0)
    for end in 1..$n {
        for start in 0..($end - 1) {
            if (open-range $cells $start $end) {
                $dp = ($dp | update $end (min2 ($dp | get $end) (($dp | get $start) + 1)))
            }
        }
    }
    $dp | get $n
}
def cell [from: int, lo: int, hi: int] { {from: $from, lo: $lo, hi: $hi} }
def interval-tests [] {
    let pairs = [[0 0] [0 9] [9 9] [2 4] [5 5] [3 3]]
    mut checked = 0
    for a in $pairs {
        for b in $pairs {
            for c in $pairs {
                let cells = [(cell 0 ($a | get 0) ($a | get 1)) (cell 1 ($b | get 0) ($b | get 1))
                             (cell 2 ($c | get 0) ($c | get 1))]
                let dp = (minimum-segments $cells)
                let ex = (exhaustive-min $cells)
                if $dp != $ex { fail $"minimum-segments ($dp) != exhaustive ($ex)" }
                if (mk-segs $cells | length) != $ex { fail "greedy is not minimal on a tiny interval case" }
                $checked = $checked + 1
            }
        }
    }
    let quads = [[0 1 2 3] [5 4 3 2] [0 0 5 5] [1 2 1 2] [2 3 2 3] [0 5 0 5] [3 1 4 1] [5 5 0 0]]
    for q in $quads {
        let cells = (0..3 | each {|i| let p = ($pairs | get ($q | get $i)); cell $i ($p | get 0) ($p | get 1) })
        let ex = (exhaustive-min $cells)
        if (minimum-segments $cells) != $ex { fail "four-cell minimum mismatch" }
        if (mk-segs $cells | length) != $ex { fail "four-cell greedy is not minimal" }
        $checked = $checked + 1
    }
    # longer cases, still exhaustively enumerable
    let long = [
        (0..11 | each {|i| cell $i (if $i mod 3 == 0 { 9 } else { 0 }) 9 })
        (0..11 | each {|i| cell $i (if $i < 6 { 0 } else { 9 }) (if $i < 6 { 4 } else { 9 }) })
        [ (cell 0 0 9) (cell 1 0 0) (cell 2 9 9) ]
    ]
    for cells in $long {
        let ex = (exhaustive-min $cells)
        if (minimum-segments $cells) != $ex { fail "long interval minimum mismatch" }
        if (mk-segs $cells | length) != $ex { fail "long greedy is not minimal" }
        $checked = $checked + 1
    }
    $checked
}
def direct-cases [] {
    let cases = [
        {e: [1 2 3 4 5 6 7 8 9], l: [10 11 12 13 14 15 16 17 18]}
        {e: [18 17 16 15 14 13 12 11 10], l: [9 8 7 6 5 4 3 2 1]}
        {e: [5 5 5 5 5 5 5 5 5], l: [5 5 5 5 5 5 5 5 5]}
        {e: [30 31 32 33 34 35 36 37 38], l: [2 5 3 40 1 7 39 8 41]}
        {e: [0 10 20 30 40 50 55 60 64], l: [2 5 7 11 13 17 19 23 29]}
        {e: [0 0 0 0 0 0 0 0 0], l: [0 0 0 0 0 0 0 0 0]}
    ]
    mut checked = 0
    for c in $cases {
        let want = (brute-clear $c.e $c.l)
        let got = (schedule $c.e $c.l Clock)
        if $got.cells != $want { fail "schedule cells disagree with exhaustive through enumeration" }
        if $got.minimum != (exact-min $want) { fail "schedule minimum is not exact" }
        if $got.greedy != $got.minimum { fail "schedule greedy is not minimal" }
        # Every witness: each through in the interval must pass, each outside must fail.
        for cl in $want {
            let a = (answers $c.e $c.l $cl.from)
            for through in 0..9 {
                let inside = ($through >= $cl.lo) and ($through <= $cl.hi)
                mut ok = true
                for j in 0..9 {
                    let chosen = if $j <= $through { $a.early } else { $a.late | get $j }
                    if not (same $chosen ($a.all | get $j)) { $ok = false }
                }
                if $ok != $inside { fail $"candidate through ($through) is not a legal witness at from=($cl.from)" }
            }
            $checked = $checked + 1
        }
    }
    $checked
}
def main [pilot:path] {
    assert (not ($pilot | path exists)) 'fresh switch test directory required'
    let rows = (build-rows)
    if ($rows | length) != 288 { fail "producer did not build 288 rows" }
    let clock = ($rows | where {|r| $r.shape == Clock and $r.key == 0 and $r.branch == 0 } | first)
    let rev = ($rows | where {|r| $r.shape == Reverse and $r.key == 0 and $r.branch == 0 } | first)
    let cor = ($rows | where {|r| $r.shape == Corrections and $r.key == 0 and $r.branch == 0 } | first)
    let tie = ($rows | where {|r| $r.shape == Ties and $r.key == 0 and $r.branch == 0 } | first)
    # Canonical-structure anchors computed outside this repository's Nu code.
    assert (($clock.plan | to json -r | hash sha256) == $CLOCK_SHA) "Clock plan bytes changed"
    assert (($rev.plan | to json -r | hash sha256) == $REVERSE_SHA) "Reverse plan bytes changed"
    assert (($cor.plan | to json -r | hash sha256) == $CORRECTIONS_SHA) "Corrections key-0 plan bytes changed"
    assert (($tie.plan | to json -r | hash sha256) == $TIES_SHA) "Ties key-0 plan bytes changed"
    # Shape rules independent of the verifier.
    for k in 0..15 {
        for b in 0..2 {
            let clk = ($rows | where {|r| $r.shape == Clock and $r.key == $k and $r.branch == $b } | first)
            let shf = ($rows | where {|r| $r.shape == Shuffle and $r.key == $k and $r.branch == $b } | first)
            let gap = ($rows | where {|r| $r.shape == Gaps and $r.key == $k and $r.branch == $b } | first)
            if $clk.plan.early != $shf.plan.early or $clk.plan.late != $shf.plan.late {
                fail "Shuffle times differ from Clock"
            }
            if $gap.plan.early != $cor.plan.early and $k == 0 {
                fail "Gaps key-0 early times differ from Corrections"
            }
        }
    }
    for k in 0..15 {
        for b in 0..2 {
            let c = ($rows | where {|r| $r.shape == Corrections and $r.key == $k and $r.branch == $b } | first)
            let g = ($rows | where {|r| $r.shape == Gaps and $r.key == $k and $r.branch == $b } | first)
            if $c.plan != $g.plan { fail "Gaps and Corrections plan differ" }
        }
    }
    let doc = (build-doc $rows)
    mkdir $pilot
    $doc | to json -r | save ($pilot | path join switches.out)
    let m = (switches $pilot)
    assert $m.ok
    assert ($m.rows == 288 and ($m.shapes | length) == 6 and $m.fits) "switch metrics incomplete"
    assert ($m.uniform.Clock and $m.uniform.Shuffle)
    for shape in $SHAPES {
        let got = ($m.shapes | where {|s| $s.shape == $shape } | first)
        let want = (local-shape $shape $rows)
        for f in [rows cells_min cells_max segments_min segments_max conflicts_min conflicts_max conflicts minimum_max plans ties deleted] {
            if ($got | get $f) != ($want | get $f) { fail $"($shape).($f) is not the independent value" }
        }
    }
    let intervals = (interval-tests)
    let direct = (direct-cases)
    # Mutation controls. Row 0 is Clock/0/0, so most reject before later rows.
    let base = $doc
    let controls = ([
        [schema reject ($base | update schema "qoredb-select/other/v1")]
        [qualification reject ($base | upsert qualification_evidence true)]
        [plan-digest reject ($base | upsert plan_sha256 "0")]
        [protocol-digest reject ($base | upsert protocol_sha256 "0")]
        [missing-row reject ($base | upsert rows ($base.rows | take 287))]
        [duplicate-row reject ($base | upsert rows ($base.rows | append ($base.rows | first)))]
        [duplicate-identity reject ($base | upsert rows (set-at $base.rows 1 {|row| $row | upsert branch 0 }))]
        [extra-row reject ($base | upsert rows ($base.rows | append ($base.rows | first)))]
        [shape reject (mutate-row0 $base {|r| $r | upsert shape "Clockx" })]
        [key reject (mutate-row0 $base {|r| $r | upsert key 16 })]
        [branch reject (mutate-row0 $base {|r| $r | upsert branch 3 })]
        [early reject (mutate-plan0 $base {|p| $p | upsert early (set-at $p.early 0 {|x| $x + 1}) })]
        [late reject (mutate-plan0 $base {|p| $p | upsert late (set-at $p.late 8 {|x| $x + 1}) })]
        [budget reject (mutate-plan0 $base {|p| $p | upsert budget 19 })]
        [plan-schema reject (mutate-plan0 $base {|p| $p | upsert schema "qoredb-goals/other/v1" })]
        [plan-task reject (mutate-plan0 $base {|p| $p | upsert task ($p.task | upsert failure_family "other") })]
        [plan-extra reject (mutate-plan0 $base {|p| $p | upsert note "x" })]
        [report-digest reject (mutate-report0 $base {|r| $r | upsert plan_sha256 "0" })]
        [report-schema reject (mutate-report0 $base {|r| $r | upsert schema "qoredb-goals/other/v1" })]
        [report-task reject (mutate-report0 $base {|r| $r | upsert task ($r.task | upsert task "qoredb.other") })]
        [report-qualification reject (mutate-report0 $base {|r| $r | upsert qualification_evidence true })]
        [missing-cells reject (mutate-report0 $base {|r| $r | reject cells })]
        [missing-segments reject (mutate-report0 $base {|r| $r | reject segments })]
        [sentinel reject (mutate-report0 $base {|r| $r | upsert cells (set-at $r.cells 0 {|x| $x | upsert from (-9223372036854775807)}) })]
        [cell-lo reject (mutate-report0 $base {|r| $r | upsert cells (set-at $r.cells 1 {|x| $x | upsert lo ((($x.lo) + 1) mod 10)}) })]
        [cell-hi reject (mutate-report0 $base {|r| $r | upsert cells (set-at $r.cells 1 {|x| $x | upsert hi ((($x.hi) + 1) mod 10)}) })]
        [cell-from reject (mutate-report0 $base {|r| $r | upsert cells (set-at $r.cells 1 {|x| $x | upsert from (($x.from) + 1)}) })]
        [segment-through reject (mutate-report0 $base {|r| $r | upsert segments (set-at $r.segments 0 {|x| $x | upsert through ((($x.through) + 1) mod 10)}) })]
        [segment-from reject (mutate-report0 $base {|r| $r | upsert segments (set-at $r.segments 0 {|x| $x | upsert from (-9223372036854775807)}) })]
        [conflict-first reject (mutate-report0 $base {|r| $r | upsert conflicts (set-at $r.conflicts 0 {|x| $x | upsert first (($x.first) + 1)}) })]
        [conflict-incompatible reject (mutate-report0 $base {|r| $r | upsert conflicts (set-at $r.conflicts 0 {|x| $x | upsert incompatible (($x.incompatible) + 1)}) })]
        [conflict-missing-field reject (mutate-report0 $base {|r| $r | upsert conflicts (set-at $r.conflicts 0 {|x| $x | reject incompatible }) })]
        [conflict-drop reject (mutate-report0 $base {|r| $r | upsert conflicts ($r.conflicts | take (($r.conflicts | length) - 1)) })]
        [conflict-extra reject (mutate-report0 $base {|r| $r | upsert conflicts ($r.conflicts | append ($r.conflicts | first)) })]
        [conflicts-missing reject (mutate-report0 $base {|r| $r | reject conflicts })]
        [conflicts-kind reject (mutate-report0 $base {|r| $r | upsert conflicts "x" })]
        [fits reject (mutate-report0 $base {|r| $r | upsert fits (not $r.fits) })]
        [extra-cell reject (mutate-report0 $base {|r| $r | upsert cells (set-at $r.cells 0 {|x| $x | upsert note "x"}) })]
        [reserialized-digest reject (mutate-report0 $base {|r|
            let p = ($base.rows | first).plan
            let weird = {late: $p.late, early: $p.early, budget: $p.budget, task: $p.task, schema: $p.schema} | to json -r | hash sha256
            $r | upsert plan_sha256 $weird
        })]
        [pretty-digest reject (mutate-report0 $base {|r|
            $r | upsert plan_sha256 (($base.rows | first).plan | to json | hash sha256)
        })]
        [accept-extras accept (do {
            let d = (mutate-report0 (mutate-row0 $base {|row| $row | upsert note "x" }) {|r| $r | upsert witness {at: 7 conflict: null} })
            $d | upsert note "top" | upsert rows ($d.rows | reverse)
        })]
    ] | each {|r| {name: ($r | get 0), expected: ($r | get 1), doc: ($r | get 2)} })
    for c in $controls {
        let got = (verdict $c.doc $c.name $pilot)
        if $got != $c.expected { fail $"control ($c.name) returned ($got), expected ($c.expected)" }
    }
    print ({schema: "qoredb-select/switch-tests/v1", ok: true, rows: 288,
        intervals: $intervals, witnesses: $direct, controls: ($controls | length),
        shapes: ($m.shapes | each {|s| {shape: $s.shape, cells: $s.cells_max, segments: $s.segments_max, ties: $s.ties, deleted: $s.deleted} })
    } | to json -r)
}
