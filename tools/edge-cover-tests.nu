# Tests for the independent Edge 023 Bundle cover verifier.
# Run from the repository root:
#   nu tools/edge-cover-tests.nu               # synthetic pilots only
#   nu tools/edge-cover-tests.nu --data DIR    # also check the real study data
# The oracle below re-derives every number with different code: union length by
# endpoint sweep, partitions as member blocks, greedy first fit rebuilt by hand.
use std assert
use ./edge-cover.nu [covers]
const FAMILIES = [One Spread Wide Twin Private Fresh]
const SLOTS = [4160 4608 5120 6144 8192]
const WINDOW = 4096
const FIXED = 240
const MEMBER = 8
const RUN = 4
const RECORD = 4608
const BELL = [1 1 2 5 15 52 203 877 4140 21147]
const FSHIFTS = {
    One: [1 1 1 1 1 1 1 1]
    Spread: [1 2 4 8 16 32 64 128]
    Wide: [1 8 32 128 256 512 1024 2048]
    Twin: [1 1 1 1 1 1 1 1]
    Private: [1 1 1 1 1 1 1 1]
    Fresh: [0 0 0 0 0 0 0 0]
}
const ZEROS = "0000000000000000000000000000000000000000000000000000000000000000"
def die [msg:string] { error make {msg: $"edge-cover-tests: ($msg)"} }
def sum [xs:list] { if ($xs | length) == 0 { 0 } else { $xs | math sum } }
def max-of [xs:list] { if ($xs | length) == 0 { 0 } else { $xs | math max } }
def mask-of [members:list] { sum ($members | each {|i| 1 | bits shl $i }) }
# Union payload and maximal-run count by endpoint sweep.
def sweep [runs:list] {
    if ($runs | length) == 0 { {payload: 0 runs: 0} } else {
    let ev = ($runs | each {|r| [{s: $r.source p: $r.start d: 1} {s: $r.source p: ($r.start + $r.len) d: -1}]} | flatten | sort-by s p)
    let n = ($ev | length)
    mut i = 0
    mut cov = 0
    mut open = 0
    mut payload = 0
    mut count = 0
    while $i < $n {
        let s0 = ($ev | get $i | get s)
        let p0 = ($ev | get $i | get p)
        mut delta = 0
        while $i < $n and (($ev | get $i | get s) == $s0) and (($ev | get $i | get p) == $p0) {
            $delta = $delta + ($ev | get $i | get d)
            $i = $i + 1
        }
        let before = $cov
        let after = $cov + $delta
        if $before == 0 and $after > 0 { $open = $p0 }
        if $before > 0 and $after == 0 {
            $payload = $payload + ($p0 - $open)
            $count = $count + 1
        }
        $cov = $after
    }
    {payload: $payload runs: $count}
    }
}
def oweight [vw:list cohorts:list members:list] {
    if (($members | each {|i| $cohorts | get $i } | uniq | length) > 1) { null } else {
        let pages = ($vw | get 0 | length)
        mut peak = 0
        for p in 0..($pages - 1) {
            let lists = ($members | each {|i| $vw | get $i | get $p })
            let sw = (sweep ($lists | flatten))
            let refs = (sum ($lists | each {|x| $x | length }))
            let size = $FIXED + $MEMBER * ($members | length) + $RUN * $refs + $sw.payload
            if $size > $peak { $peak = $size }
        }
        $peak
    }
}
def oweights [vw:list cohorts:list] {
    let n = ($vw | length)
    let end = (1 | bits shl $n) - 1
    let members = (0..($n - 1) | each {|i| $i })
    mut out = []
    for m in 0..$end {
        let w = if $m == 0 { 0 } else {
            oweight $vw $cohorts ($members | where {|i| ((($m | bits shr $i) | bits and 1) == 1) })
        }
        $out = ($out | append ($w | default (-1)))
    }
    $out
}
# Set partitions as blocks of view indices; keeps the least peak and its witness.
def owalk [n:int w:list idx:int blocks:list state:record] {
    if $idx == $n {
        let masks = ($blocks | each {|b| mask-of $b })
        let peak = (max-of ($masks | each {|m| $w | get $m }))
        let k = ($masks | length)
        let cur = ($state.peaks | get ($k - 1))
        let next = if $cur < 0 or $peak < $cur {
            {peaks: ($state.peaks | update ($k - 1) $peak) masks: ($state.masks | update ($k - 1) $masks)}
        } else {
            {peaks: $state.peaks masks: $state.masks}
        }
        ($next | merge {seen: ($state.seen + 1)})
    } else {
        mut s = $state
        if ($blocks | length) > 0 {
            for g in 0..(($blocks | length) - 1) {
                let nb = ($blocks | update $g (($blocks | get $g) | append $idx))
                if (($w | get (mask-of ($nb | get $g))) >= 0) {
                    $s = (owalk $n $w ($idx + 1) $nb $s)
                }
            }
        }
        if (($w | get (mask-of [$idx])) >= 0) {
            $s = (owalk $n $w ($idx + 1) ($blocks | append [[$idx]]) $s)
        }
        $s
    }
}
def opartitions [n:int w:list] {
    owalk $n $w 0 [] {peaks: (0..($n - 1) | each {|i| -1}), masks: (0..($n - 1) | each {|i| []}), seen: 0}
}
def ofirst [n:int w:list cap:int] {
    let singles = (0..($n - 1) | each {|i| $w | get (1 | bits shl $i) })
    if (($singles | where {|x| $x < 0 or $x > $cap } | length) > 0) { null } else {
        mut bins = []
        for i in 0..($n - 1) {
            let b = (1 | bits shl $i)
            let hit = ($bins | enumerate | where {|e|
                let x = ($w | get (($bins | get $e.index) | bits or $b))
                $x >= 0 and $x <= $cap
            } | first 1)
            if ($hit | length) == 0 {
                $bins = ($bins | append $b)
            } else {
                let j = ($hit | get 0 | get index)
                $bins = ($bins | update $j (($bins | get $j) | bits or $b))
            }
        }
        {masks: $bins peak_bytes: (max-of ($bins | each {|m| $w | get $m }))}
    }
}
def omin-groups [minima:list cap:int] {
    let hits = ($minima | enumerate | where {|e| $e.item >= 0 and $e.item <= $cap })
    if ($hits | length) == 0 { null } else { ($hits | get 0 | get index) + 1 }
}
def fam-segments [family:string i:int bytes:int] {
    if $family == "Fresh" {
        if $i == 0 { [{src: 0 at: 0 len: $bytes}] } else { [{src: (100 + $i) at: 0 len: $bytes}] }
    } else if $i == 0 {
        [{src: 0 at: 0 len: $bytes}]
    } else {
    let n = (($FSHIFTS | get $family) | get ($i - 1))
    let edits = if $family == "Twin" {
        [{at: 1 drop: 0 add: 1} {at: 4094 drop: 1 add: 1} {at: 4095 drop: 1 add: 1}]
    } else {
        [{at: 1 drop: 0 add: $n}]
    }
    let shift = ((sum ($edits | each {|e| $e.add})) - (sum ($edits | each {|e| $e.drop})))
    mut segs = []
    mut cursor = 0
    mut slot = 1
    for e in $edits {
        let gap = $e.at - $cursor
        if $gap > 0 { $segs = ($segs | append {src: 0 at: $cursor len: $gap}) }
        $segs = ($segs | append {src: ($i * 4 + $slot) at: 0 len: $e.add})
        $slot = $slot + 1
        $cursor = $e.at + $e.drop
    }
    let rest = $bytes - $shift - $cursor
    if $rest > 0 { $segs = ($segs | append {src: 0 at: $cursor len: $rest}) }
    $segs
    }
}
def fam-windows [family:string i:int bytes:int] {
    let segs = (fam-segments $family $i $bytes)
    mut tasks = []
    mut at = 0
    for s in $segs {
        $tasks = ($tasks | append {src: $s.src start: $s.at out: $at len: $s.len})
        $at = $at + $s.len
    }
    if $at != $bytes { die $"($family) view ($i) totals ($at) != ($bytes)" }
    let pages = (($bytes + $WINDOW - 1) // $WINDOW)
    mut out = []
    for p in 0..($pages - 1) {
        let lo = $p * $WINDOW
        let hi = ([($lo + $WINDOW) $bytes] | math min)
        mut runs = []
        for t in $tasks {
            let a = ([$t.out $lo] | math max)
            let b = ([($t.out + $t.len) $hi] | math min)
            if $b > $a { $runs = ($runs | append {source: $t.src start: ($t.start + $a - $t.out) len: ($b - $a)}) }
        }
        $out = ($out | append [$runs])
    }
    $out
}
def plan-fam [family:string pages:int tail:int] {
    let bytes = ($pages - 1) * $WINDOW + $tail
    {
        schema: "qoredb-goals/edge-space/v1"
        task: {task: "qoredb.multi-pb" failure_family: "cold-edge-closure"}
        record_bytes: $RECORD
        views: (0..8 | each {|i| {cohort: (if $family == "Private" and $i >= 5 {1} else {0}) windows: (fam-windows $family $i $bytes)}})
    }
}
def gwindows [i:int pages:int tail:int offscale:int] {
    mut out = []
    for p in 0..($pages - 1) {
        let win = if $p == ($pages - 1) { $tail } else { $WINDOW }
        if $i == 0 {
            $out = ($out | append [[{source: 0 start: ($p * $WINDOW) len: $win}]])
        } else if $p == 0 {
            let lit = (1 + (($i * 7 + 3) mod 41))
            $out = ($out | append [[{source: 0 start: 0 len: 2} {source: $i start: 0 len: $lit} {source: 0 start: 2 len: ($win - 2 - $lit)}]])
        } else {
            let off = (1 + (($i * 461 + 5) mod $offscale))
            $out = ($out | append [[{source: 0 start: ($p * $WINDOW - $off) len: $win}]])
        }
    }
    $out
}
def plan-generic [family:string n:int pages:int tail:int offscale:int] {
    let bytes = ($pages - 1) * $WINDOW + $tail
    let edge = (($n + 1) // 2)
    {
        schema: "qoredb-goals/edge-space/v1"
        task: {task: "qoredb.multi-pb" failure_family: "cold-edge-closure"}
        record_bytes: $RECORD
        views: (0..($n - 1) | each {|i| {cohort: (if $family == "Private" and $i >= $edge {1} else {0}) windows: (gwindows $i $pages $tail $offscale)}})
    }
}
def plan-path [dir:path family:string] { ($dir | path join "plans") | path join $"($family).json" }
def oracle-row [family:string plan:record sha:string] {
    let views = ($plan | get views)
    let n = ($views | length)
    let vw = ($views | each {|v| $v.windows})
    let cohorts = ($views | each {|v| $v.cohort})
    let w = (oweights $vw $cohorts)
    let part = (opartitions $n $w)
    let minima = ($part | get peaks)
    let frontier = (0..($n - 1) | each {|k|
        let m = ($minima | get $k)
        if $m < 0 { [null] } else { [{masks: ($part | get masks | get $k) peak_bytes: $m}] }
    } | flatten)
    let slots = ($SLOTS | each {|width|
        let k = (omin-groups $minima $width)
        {width: $width best: (if $k == null { null } else { $frontier | get ($k - 1) }) first_fit: (ofirst $n $w $width)}
    })
    let kstar = (omin-groups $minima $RECORD)
    {
        family: $family
        report: {
            schema: "qoredb-goals/edge-space-report/v1"
            task: ($plan | get task)
            plan_sha256: $sha
            qualification_evidence: false
            record_bytes: $RECORD
            best: (if $kstar == null { null } else { $frontier | get ($kstar - 1) })
            first_fit: (ofirst $n $w $RECORD)
            frontier: $frontier
        }
        slots: $slots
    }
}
def stage [dir:path plans:list] {
    mkdir ($dir | path join "plans")
    for p in $plans { $p.plan | to json | save --force (plan-path $dir $p.family) }
    let rows = ($plans | each {|p|
        oracle-row $p.family $p.plan (open --raw (plan-path $dir $p.family) | hash sha256)
    })
    $rows | to json | save --force ($dir | path join "covers.out")
    $rows
}
def exp-minima [report:record] {
    ($report | get frontier) | each {|x| if $x == null { [-1] } else { [($x | get peak_bytes)] } } | flatten
}
def groups-of [p:any] { if $p == null { null } else { $p | get masks | length } }
def peak-of [p:any] { if $p == null { null } else { $p | get peak_bytes } }
def check-oracle [label:string dir:path] {
    let got = (covers $dir)
    if not ($got | get ok) { die $"($label) not ok" }
    let headers = ($got | get headers)
    if ($headers | get record_bytes) != $RECORD { die $"($label) header record" }
    if ($headers | get slots) != $SLOTS { die $"($label) header slots" }
    assert (($headers | get partitions_bell9) == 21147) "Bell(9)"
    let rows = (open --raw ($dir | path join "covers.out") | from json)
    let fams = ($got | get families)
    if ($fams | length) != ($rows | length) { die $"($label) family count" }
    for e in ($rows | enumerate) {
        let row = $e.item
        let f = ($fams | get $e.index)
        if ($f | get family) != ($row | get family) { die $"($label) family order" }
        let em = (exp-minima ($row | get report))
        if ($f | get minima) != $em { die $"($label) ($row.family) minima" }
        if ($f | get singleton_peak) != ($em | get (($em | length) - 1)) { die $"($label) ($row.family) singleton" }
        let plan = (open --raw (plan-path $dir ($row | get family)) | from json)
        let cohorts = ($plan | get views | each {|v| $v.cohort})
        let ncohort = ($cohorts | uniq | length)
        if ($f | get star | get record) != ($em | get ($ncohort - 1)) {
            die $"($label) ($row.family) star record"
        }
        if ($f | get star | get record) != (($f | get star | get overhead) + ($f | get star | get payload)) {
            die $"($label) ($row.family) star identity"
        }
        let star = ($f | get star)
        if ($star | get overhead) != ($FIXED + $MEMBER * $star.members + $RUN * $star.refs) {
            die $"($label) ($row.family) star overhead"
        }
        if ($star | get sharing_ppm) != ($star | get payload) * 1000000 // ($star | get raw_payload) {
            die $"($label) ($row.family) star sharing"
        }
        let n = ($plan | get views | length)
        let sizes = ($cohorts | uniq | each {|c| $cohorts | where {|x| $x == $c} | length })
        if ($f | get masks_feasible) != (sum ($sizes | each {|s| (1 | bits shl $s) - 1 })) {
            die $"($label) ($row.family) feasible masks"
        }
        for s in (($row | get slots) | enumerate) {
            let m = ($f | get slots | get $s.index)
            let x = $s.item
            if ($m | get width) != ($x | get width) { die $"($label) width order" }
            if ($m | get feasible) != (($x | get best) != null) { die $"($label) ($row.family) feasible ($x.width)" }
            if ($m | get groups) != (groups-of ($x | get best)) { die $"($label) ($row.family) groups ($x.width)" }
            if ($m | get best_peak) != (peak-of ($x | get best)) { die $"($label) ($row.family) peak ($x.width)" }
            if ($m | get first_fit_groups) != (groups-of ($x | get first_fit)) { die $"($label) ($row.family) fit groups ($x.width)" }
            if ($m | get first_fit_peak) != (peak-of ($x | get first_fit)) { die $"($label) ($row.family) fit peak ($x.width)" }
        }
    }
    $got
}
def rows-of [dir:path] { open --raw ($dir | path join "covers.out") | from json }
def save-rows [dir:path rows:list] { $rows | to json | save --force ($dir | path join "covers.out") }
def plan-of [dir:path family:string] { open --raw (plan-path $dir $family) | from json }
def save-plan [dir:path family:string plan:record] { $plan | to json | save --force (plan-path $dir $family) }
def clone-pilot [src:path dst:path] {
    rm -r -f $dst
    cp -r $src $dst
    $dst
}
def expect-fail [dir:path label:string expect:string] {
    let r = (try { covers $dir | to json -r } catch {|e| $"FAIL:($e.msg)" })
    if not ($r | str starts-with "FAIL:") { die $"($label) was accepted" }
    if $expect != "" and not ($r | str contains $expect) { die $"($label) reported ($r)" }
    $label
}
# Replace one element of a list or table by index (integer cell paths are columns).
def replaced [xs:list idx:int value:any] {
    $xs | enumerate | each {|e| if $e.index == $idx { $value } else { $e.item } }
}
def set-report [rows:list idx:int report:record] {
    let r = ($rows | get $idx)
    replaced $rows $idx ($r | update report $report)
}
def set-slot [rows:list idx:int sidx:int slot:record] {
    let r = ($rows | get $idx)
    let slots = (replaced ($r | get slots) $sidx $slot)
    replaced $rows $idx ($r | update slots $slots)
}
def set-frontier [rows:list idx:int k:int entry:any] {
    let r = ($rows | get $idx)
    let fr = (replaced ($r | get report | get frontier) $k $entry)
    set-report $rows $idx (($r | get report) | update frontier $fr)
}
def set-run [plan:record vi:int wi:int ri:int run:record] {
    let ws = ($plan | get views | get $vi | get windows)
    let wi_new = (replaced ($ws | get $wi) $ri $run)
    let v = ($plan | get views | get $vi)
    $plan | update views (replaced ($plan | get views) $vi ($v | update windows (replaced $ws $wi $wi_new)))
}
def tamper-suite [root:path small:path split:path nine:path] {
    mut cases = []
    let base = (clone-pilot $small ($root | path join "tamper-sha"))
    let rows = (rows-of $base)
    save-rows $base (set-report $rows 0 (($rows | get 0 | get report) | update plan_sha256 $ZEROS))
    $cases = ($cases | append (expect-fail $base "sha" "plan_sha256"))
    let base = (clone-pilot $small ($root | path join "tamper-peak"))
    let rows = (rows-of $base)
    let p0 = ($rows | get 0 | get report | get frontier | get 0)
    save-rows $base (set-frontier $rows 0 0 ($p0 | update peak_bytes (($p0 | get peak_bytes) + 1)))
    $cases = ($cases | append (expect-fail $base "peak" "peak"))
    let base = (clone-pilot $small ($root | path join "tamper-mask"))
    let rows = (rows-of $base)
    let p1 = ($rows | get 0 | get report | get frontier | get 1)
    let m = ($p1 | get masks | get 0)
    save-rows $base (set-frontier $rows 0 1 ($p1 | update masks [$m $m]))
    $cases = ($cases | append (expect-fail $base "mask" "overlap"))
    let base = (clone-pilot $small ($root | path join "tamper-slot"))
    let rows = (rows-of $base)
    save-rows $base (replaced $rows 0 (($rows | get 0) | update slots (($rows | get 0 | get slots) | drop 1)))
    $cases = ($cases | append (expect-fail $base "slot" "slots"))
    let base = (clone-pilot $small ($root | path join "tamper-infeasible"))
    let rows = (rows-of $base)
    save-rows $base (set-slot $rows 1 0 (($rows | get 1 | get slots | get 0) | update best {masks: [1] peak_bytes: 5000}))
    $cases = ($cases | append (expect-fail $base "infeasible" "no feasible partition"))
    let base = (clone-pilot $small ($root | path join "tamper-task"))
    let rows = (rows-of $base)
    save-rows $base (set-report $rows 2 (($rows | get 2 | get report) | update task {task: "qoredb.multi-pb" failure_family: "other"}))
    $cases = ($cases | append (expect-fail $base "task" "task"))
    let base = (clone-pilot $small ($root | path join "tamper-order"))
    let rows = (rows-of $base)
    save-rows $base ([($rows | get 1) ($rows | get 0)] | append ($rows | skip 2))
    $cases = ($cases | append (expect-fail $base "order" "is not"))
    let base = (clone-pilot $small ($root | path join "tamper-nocovers"))
    rm -r -f ($base | path join "covers.out")
    $cases = ($cases | append (expect-fail $base "nocovers" "missing covers.out"))
    let base = (clone-pilot $small ($root | path join "tamper-envelope"))
    let rws = (rows-of $base)
    {schema: "bad/v1" plan_sha256: "x" protocol_sha256: "y" qualification_evidence: false rows: $rws} | to json | save --force ($base | path join "covers.out")
    $cases = ($cases | append (expect-fail $base "envelope" "covers.out schema"))
    let base = (clone-pilot $split ($root | path join "tamper-fit"))
    let rows = (rows-of $base)
    let ff = ($rows | get 0 | get report | get first_fit)
    if (groups-of $ff) < 2 { die "split pilot first fit did not split" }
    save-rows $base (set-report $rows 0 (($rows | get 0 | get report) | update first_fit ($ff | update masks (($ff | get masks) | reverse))))
    $cases = ($cases | append (expect-fail $base "fit" "first fit"))
    let base = (clone-pilot $split ($root | path join "tamper-slotpeak"))
    let rows = (rows-of $base)
    let sb = ($rows | get 0 | get slots | get 1 | get best)
    save-rows $base (set-slot $rows 0 1 (($rows | get 0 | get slots | get 1) | update best ($sb | update peak_bytes (($sb | get peak_bytes) + 1))))
    $cases = ($cases | append (expect-fail $base "slotpeak" "peak"))
    let base = (clone-pilot $split ($root | path join "tamper-width"))
    let plan = (plan-of $base "One")
    save-plan $base "One" ($plan | update record_bytes 4096)
    $cases = ($cases | append (expect-fail $base "width" "record_bytes"))
    let base = (clone-pilot $nine ($root | path join "tamper-run"))
    let plan = (plan-of $base "One")
    let r0 = ($plan | get views | get 1 | get windows | get 1 | get 0)
    save-plan $base "One" (set-run $plan 1 1 0 ($r0 | update start (($r0 | get start) + 1)))
    $cases = ($cases | append (expect-fail $base "run" "start"))
    let base = (clone-pilot $nine ($root | path join "tamper-source"))
    let plan = (plan-of $base "One")
    let r0 = ($plan | get views | get 2 | get windows | get 0 | get 1)
    save-plan $base "One" (set-run $plan 2 0 1 ($r0 | update source 5))
    $cases = ($cases | append (expect-fail $base "source" "share"))
    let base = (clone-pilot $nine ($root | path join "tamper-mixed"))
    let rows = (rows-of $base)
    save-rows $base (set-frontier $rows 4 0 {masks: [511] peak_bytes: 999999})
    $cases = ($cases | append (expect-fail $base "mixed" "mixed-cohort"))
    let base = (clone-pilot $nine ($root | path join "tamper-tail"))
    let plan = (plan-of $base "Twin")
    let r0 = ($plan | get views | get 1 | get windows | get 1 | get 0)
    save-plan $base "Twin" (set-run $plan 1 1 0 ($r0 | update len (($r0 | get len) + 1)))
    $cases = ($cases | append (expect-fail $base "tail" "tail"))
    $cases
}
def main [--data:path, --keep] {
    let root = $"/tmp/opencode/edge-cover-pilot-(random uuid)"
    let small = ($root | path join "small-pilot")
    let split = ($root | path join "split-pilot")
    let nine = ($root | path join "nine-pilot")
    mkdir $root
    stage $small ($FAMILIES | each {|f| {family: $f plan: (plan-generic $f 4 2 901 200)}}) | ignore
    let small_got = (check-oracle "small" $small)
    assert ((($small_got | get families) | get 4 | get minima | get 0) == -1) "private small pilot has a cohort split"
    assert ((($small_got | get families) | get 0 | get minima | get 0) >= 0) "one small pilot coalesces"
    stage $split ($FAMILIES | each {|f| {family: $f plan: (plan-generic $f 6 3 700 4000)}}) | ignore
    let split_got = (check-oracle "split" $split)
    assert ((($split_got | get families) | get 0 | get slots | get 0 | get feasible) == false) "4160 is infeasible"
    stage $nine ($FAMILIES | each {|f| {family: $f plan: (plan-fam $f 2 901)}}) | ignore
    let nine_got = (check-oracle "nine" $nine)
    for f in ($nine_got | get families) {
        let want = if ($f | get family) == "Twin" { 24 } else { 8 }
        assert (($f | get recipe_runs) == $want) $"recipe runs ($f | get family)"
        assert ((($f | get slots | get 0) | get feasible) == false) $"4160 infeasible ($f | get family)"
        assert ((($f | get minima | get 8)) >= 0) $"singleton minimum ($f | get family)"
    }
    assert ((($nine_got | get families) | get 4 | get minima | get 0) == -1) "private nine pilot mixes cohorts"
    assert ((($nine_got | get families) | get 5 | get recipe_runs) == 8) "fresh sources"
    let cases = (tamper-suite $root $small $split $nine)
    let data_summary = if $data != null {
        let got = (covers $data)
        if not ($got | get ok) { die "study data not ok" }
        {
            families: (($got | get families) | length)
            slots: ((($got | get families) | length) * ($SLOTS | length))
            partitions: (($got | get families) | get 0 | get partitions)
            covers_sha256: ($got | get headers | get covers_sha256)
        }
    } else { null }
    if not $keep { rm -r -f $root }
    {
        schema: "qoredb-edge/covers-tests/v1"
        ok: true
        pilots: ["small-pilot" "split-pilot" "nine-pilot"]
        tampered: ($cases | length)
        cases: $cases
        small_slots: (($small_got | get families) | get 0 | get slots | length)
        split_groups: (($split_got | get families) | get 0 | get slots | each {|s| $s.groups | default (-1)})
        nine_partitions: (($nine_got | get families) | get 0 | get partitions)
        data: $data_summary
        kept: (if $keep { $root } else { null })
    } | to json -r
}
