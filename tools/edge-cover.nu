# Independent exhaustive partition and record verifier for Edge 023.
export const WINDOW = 4096
export const GUARD = 64
export const PROOF = 160
export const HEADER = 16
export const FIXED = 240
export const MEMBER = 8
export const RUN = 4
export const RECORD_BYTES = 4608
export const FAMILIES = [One Spread Wide Twin Private Fresh]
export const SLOTS = [4160 4608 5120 6144 8192]
export const BELL = [1 1 2 5 15 52 203 877 4140 21147 115975 678570 4213597]
export const TASK = {task: "qoredb.multi-pb" failure_family: "cold-edge-closure"}
export const SHIFTS = {One: [1 1 1 1 1 1 1 1] Spread: [1 2 4 8 16 32 64 128] Wide: [1 8 32 128 256 512 1024 2048] Twin: [1 1 1 1 1 1 1 1] Private: [1 1 1 1 1 1 1 1] Fresh: [0 0 0 0 0 0 0 0]}
def fail [msg:string] { error make {msg: $"edge-cover: ($msg)"} }
def sum [xs:list] { if ($xs | length) == 0 { 0 } else { $xs | math sum } }
def max-of [xs:list] { if ($xs | length) == 0 { 0 } else { $xs | math max } }
def load-json [p:path] { try { open --raw $p | from json } catch {|e| fail $"unreadable json: ($e.msg)"} }
def is-list [v:any] { let d = ($v | describe); ($d | str starts-with "list") or ($d | str starts-with "table") }
def is-record [v:any] { (($v | describe) | str starts-with "record") }
def req [rec:any key:string label:string] {
    if not (is-record $rec) or not ($key in ($rec | columns)) { fail $"($label) misses ($key)" }
    $rec | get $key
}
def keys-are [rec:any want:list label:string] {
    if not (is-record $rec) { fail $"($label) is not a record" }
    let got = ($rec | columns | sort)
    if $got != ($want | sort) { fail $"($label) keys ($got | to json -r)" }
}
def mask-members [mask:int n:int] {
    if $mask == 0 { [] } else {
        mut out = []
        for i in 0..($n - 1) { if ((($mask | bits shr $i) | bits and 1) == 1) { $out = ($out | append $i) } }
        $out
    }
}
# Maximal source intervals of the union, as edge_space::pool derives them.
def union-runs [runs:list] {
    let sorted = ($runs | sort-by source start)
    mut out = []
    for r in $sorted {
        let total = ($out | length)
        if $total == 0 { $out = ($out | append $r) } else {
            let last = ($out | get ($total - 1))
            let end = $last.start + $last.len
            if $last.source == $r.source and $end >= $r.start {
                let stop = ([$end ($r.start + $r.len)] | math max)
                $out = ($out | update ($total - 1) {source: $last.source start: $last.start len: ($stop - $last.start)})
            } else { $out = ($out | append $r) }
        }
    }
    $out
}
# Per-page cost: payload from the merged union, one 4 B charge per referenced
# run (edge_space::pool returns the pre-merge run count).
def page-parts [view_windows:list members:list page:int] {
    let lists = ($members | each {|i| $view_windows | get $i | get $page })
    let merged = (union-runs ($lists | flatten))
    let refs = (sum ($lists | each {|x| $x | length }))
    let members_n = ($members | length)
    let payload = (sum ($merged | each {|r| $r.len}))
    let overhead = $FIXED + $MEMBER * $members_n + $RUN * $refs
    {payload: $payload runs: ($merged | length) refs: $refs members: $members_n overhead: $overhead record: ($overhead + $payload)}
}
# Peak record over every page; null when the mask mixes cohorts.
def set-weight [view_windows:list members:list cohorts:list] {
    if (($members | each {|i| $cohorts | get $i } | uniq | length) > 1) { null } else {
        let pages = ($view_windows | get 0 | length)
        mut peak = 0
        for p in 0..<$pages {
            let rec = (page-parts $view_windows $members $p)
            if $rec.record > $peak { $peak = $rec.record }
        }
        $peak
    }
}
def all-weights [view_windows:list cohorts:list] {
    let n = ($view_windows | length)
    mut out = []
    for m in 0..<(1 | bits shl $n) {
        let w = if $m == 0 { 0 } else { set-weight $view_windows (mask-members $m $n) $cohorts }
        $out = ($out | append ($w | default (-1)))
    }
    $out
}
# Enumerate every unrestricted set partition once (restricted growth strings)
# and keep the exact minimum peak for each group count (-1 = infeasible).
def walk [n:int weights:list idx:int masks:list state:record] {
    if $idx == $n {
        let peak = (max-of ($masks | each {|m| $weights | get $m }))
        let k = ($masks | length)
        let cur = ($state.best | get ($k - 1))
        let nb = if $cur < 0 or $peak < $cur { $state.best | update ($k - 1) $peak } else { $state.best }
        {best: $nb seen: ($state.seen + 1)}
    } else {
        mut s = $state
        let used = ($masks | length)
        for g in 0..<$used {
            let nm = (($masks | get $g) | bits or (1 | bits shl $idx))
            if (($weights | get $nm) >= 0) { $s = (walk $n $weights ($idx + 1) ($masks | update $g $nm) $s) }
        }
        let nm = (1 | bits shl $idx)
        if (($weights | get $nm) >= 0) { $s = (walk $n $weights ($idx + 1) ($masks | append $nm) $s) }
        $s
    }
}
def partitions [n:int weights:list] { walk $n $weights 0 [] {best: (0..($n - 1) | each {|i| -1}), seen: 0} }
def expected-partitions [cohorts:list] { $cohorts | uniq | each {|c| $BELL | get ($cohorts | where {|x| $x == $c} | length) } | math product }
# Ordered first fit over view index order, as Space::first_fit runs it.
def first-fit [n:int weights:list cap:int] {
    let singles = (0..($n - 1) | each {|i| $weights | get (1 | bits shl $i) })
    if (($singles | where {|w| $w < 0 or $w > $cap } | length) > 0) { null } else {
        mut masks = []
        for i in 0..($n - 1) {
            let b = (1 | bits shl $i)
            mut placed = false
            for j in 0..<($masks | length) {
                if not $placed {
                    let nm = (($masks | get $j) | bits or $b)
                    let w = ($weights | get $nm)
                    if $w >= 0 and $w <= $cap {
                        $masks = ($masks | update $j $nm)
                        $placed = true
                    }
                }
            }
            if not $placed { $masks = ($masks | append $b) }
        }
        {masks: $masks peak_bytes: (max-of ($masks | each {|m| $weights | get $m }))}
    }
}
def min-groups [minima:list cap:int] {
    let hits = ($minima | enumerate | where {|e| $e.item >= 0 and $e.item <= $cap })
    if ($hits | length) == 0 { null } else { ($hits | get 0 | get index) + 1 }
}
# Validate one committed placement and return its peak.
def check-placement [p:any k:int weights:list n:int cap:int label:string] {
    keys-are $p [masks peak_bytes] $label
    let masks = (req $p masks $label); let peak = (req $p peak_bytes $label)
    if not (is-list $masks) { fail $"($label) masks is not a list" }
    if ($masks | length) != $k { fail $"($label) has ($masks | length) groups, expected ($k)" }
    let end = ((1 | bits shl $n) - 1)
    mut seen = 0
    for m in $masks {
        if ($m | describe) != "int" or $m <= 0 or $m > $end { fail $"($label) mask ($m) is not an in-range integer" }
        if (($m | bits and $seen) != 0) { fail $"($label) masks overlap at ($m)" }
        $seen = ($seen | bits or $m)
        let w = ($weights | get $m)
        if $w < 0 { fail $"($label) mask ($m) mixes grant cohorts" }
        if $w > $cap { fail $"($label) mask ($m) costs ($w) over slot ($cap)" }
    }
    if $seen != $end { fail $"($label) masks do not cover every view" }
    let worst = (max-of ($masks | each {|m| $weights | get $m }))
    if $peak != $worst { fail $"($label) peak ($peak) is not the largest group ($worst)" }
    $peak
}
def same-placement? [a:any b:any] {
    if $a == null or $b == null { ($a == null and $b == null) } else {
        (($a | get masks) == ($b | get masks)) and (($a | get peak_bytes) == ($b | get peak_bytes))
    }
}
# Expected run recipe for one view of a full fixture, in output order.
def segments-of [family:string i:int shifts:list bytes:int] {
    if $family == "Fresh" {
        if $i == 0 { [{slot: 0 src: 0 len: $bytes}] } else { [{slot: $i src: 0 len: $bytes}] }
    } else if $i == 0 {
        [{slot: 0 src: 0 len: $bytes}]
    } else {
        let n = ($shifts | get ($i - 1))
        let edits = if $family == "Twin" {
            [{at: 1 remove: 0 len: 1} {at: 4094 remove: 1 len: 1} {at: 4095 remove: 1 len: 1}]
        } else {
            [{at: 1 remove: 0 len: $n}]
        }
        let net = ((sum ($edits | each {|e| $e.len})) - (sum ($edits | each {|e| $e.remove})))
        mut out = []
        mut cursor = 0
        mut slot = 1
        for e in $edits {
            if $e.at > $cursor { $out = ($out | append {slot: 0 src: $cursor len: ($e.at - $cursor)}) }
            $out = ($out | append {slot: $slot src: 0 len: $e.len})
            $slot = $slot + 1
            $cursor = $e.at + $e.remove
        }
        let tail_len = $bytes - $net - $cursor
        if $tail_len > 0 { $out = ($out | append {slot: 0 src: $cursor len: $tail_len}) }
        $out
    }
}
def split-windows [segments:list bytes:int window:int] {
    let pages = (($bytes + $window - 1) // $window)
    mut segs = []
    mut at = 0
    for s in $segments {
        $segs = ($segs | append ($s | merge {out: $at}))
        $at = $at + $s.len
    }
    mut out = []
    for p in 0..<$pages {
        let lo = $p * $window
        let hi = ([($lo + $window) $bytes] | math min)
        mut runs = []
        for s in $segs {
            let a = ([$s.out $lo] | math max)
            let b = ([($s.out + $s.len) $hi] | math min)
            if $b > $a { $runs = ($runs | append {slot: $s.slot start: ($s.src + ($a - $s.out)) len: ($b - $a)}) }
        }
        $out = ($out | append [$runs])
    }
    $out
}
# Exact recipe, source provenance and literal count for a 9-view fixture.
def check-recipe [family:string shape:record] {
    let shifts = ($SHIFTS | get $family)
    mut labels = []
    for i in 0..<$shape.n {
        let expected = (split-windows (segments-of $family $i $shifts $shape.bytes) $shape.bytes $WINDOW)
        let actual = ($shape.view_windows | get $i)
        if ($expected | length) != ($actual | length) { fail $"($family) view ($i) window count changed" }
        for p in 0..<$shape.windows {
            let er = ($expected | get $p)
            let ar = ($actual | get $p)
            if ($er | length) != ($ar | length) { fail $"($family) view ($i) window ($p) has ($ar | length) runs, recipe has ($er | length)" }
            for q in 0..<($er | length) {
                let e = ($er | get $q)
                let a = ($ar | get $q)
                if $a.len != $e.len { fail $"($family) view ($i) window ($p) run ($q) length ($a.len) != ($e.len)" }
                if $a.start != $e.start { fail $"($family) view ($i) window ($p) run ($q) start ($a.start) != ($e.start)" }
                $labels = ($labels | append {view: $i slot: $e.slot source: $a.source})
            }
        }
    }
    let own = ($labels | where slot > 0)
    for x in ($labels | where slot == 0) {
        if $x.source != 0 { fail $"($family) view ($x.view) base run uses source ($x.source), not 0" }
    }
    for x in $own {
        if $x.source <= 0 { fail $"($family) view ($x.view) literal run uses source ($x.source)" }
    }
    let keys = ($own | each {|x| {view: $x.view slot: $x.slot} } | uniq)
    let per_key = ($keys | each {|k|
        let all = ($own | where {|x| $x.view == $k.view and $x.slot == $k.slot} | get source | uniq)
        if ($all | length) != 1 { fail $"($family) view ($k.view) literal ($k.slot) changes source" }
        $all | get 0
    })
    if ($per_key | uniq | length) != ($per_key | length) { fail $"($family) two literal sources share one byte source" }
    ($keys | length)
}
def check-plan [family:string plan:any sha:string profile:any] {
    keys-are $plan [schema task record_bytes views] $"($family) plan"
    if (req $plan schema $"($family) plan") != "qoredb-goals/edge-space/v1" { fail $"($family) plan schema" }
    let task = (req $plan task $"($family) plan")
    keys-are $task [task failure_family] $"($family) task"
    let tok = (req $task task $"($family) task"); let fam = (req $task failure_family $"($family) task")
    if not (($tok =~ '^[A-Za-z0-9._-]{1,120}$') and ($fam =~ '^[A-Za-z0-9._-]{1,120}$') and $tok != "." and $tok != ".." and $fam != "." and $fam != "..") {
        fail $"($family) task token"
    }
    let declared = (req $plan record_bytes $"($family) plan")
    if $declared != $RECORD_BYTES { fail $"($family) record_bytes ($declared) != ($RECORD_BYTES)" }
    let views = (req $plan views $"($family) plan")
    if not (is-list $views) { fail $"($family) views is not a list" }
    let n = ($views | length)
    if $n < 1 or $n > 12 { fail $"($family) has ($n) views" }
    if $profile != null and $n != $profile.bodies { fail $"($family) views ($n) != profile bodies ($profile.bodies)" }
    let wcount = ((req ($views | get 0) windows $"($family) view 0") | length)
    if $wcount < 1 or $wcount > 32 { fail $"($family) has ($wcount) windows" }
    if $profile != null and $wcount != (($profile.bytes + $profile.window - 1) // $profile.window) { fail $"($family) windows ($wcount) != profile pages" }
    mut tail = 0
    mut bytes = 0
    mut vw = []
    mut cohorts = []
    for vi in 0..<$n {
        let view = ($views | get $vi)
        keys-are $view [cohort windows] $"($family) view ($vi)"
        let cohort = (req $view cohort $"($family) view ($vi)")
        if ($cohort | describe) != "int" or $cohort < 0 { fail $"($family) view ($vi) cohort" }
        $cohorts = ($cohorts | append $cohort)
        let wins = (req $view windows $"($family) view ($vi)")
        if not (is-list $wins) or ($wins | length) != $wcount { fail $"($family) view ($vi) window list" }
        mut total = 0
        mut blocks = []
        for p in 0..<$wcount {
            let runs = ($wins | get $p)
            if not (is-list $runs) or ($runs | length) < 1 or ($runs | length) > 32 { fail $"($family) view ($vi) window ($p) run count" }
            mut wbytes = 0
            mut clean = []
            for r in $runs {
                keys-are $r [source start len] $"($family) run"
                let source = (req $r source $"($family) run")
                let start = (req $r start $"($family) run")
                let len = (req $r len $"($family) run")
                if ($source | describe) != "int" or $source < 0 or ($start | describe) != "int" or $start < 0 or ($len | describe) != "int" or $len < 1 or $start + $len > 4294967295 {
                    fail $"($family) view ($vi) window ($p) run field"
                }
                $wbytes = $wbytes + $len
                $clean = ($clean | append {source: $source start: $start len: $len})
            }
            if $p == ($wcount - 1) {
                if $vi == 0 { $tail = $wbytes } else if $wbytes != $tail { fail $"($family) view ($vi) tail ($wbytes) != ($tail)" }
                if $vi == 0 and ($tail < 1 or $tail > $WINDOW) { fail $"($family) view ($vi) tail width ($wbytes)" }
            } else if $wbytes != $WINDOW { fail $"($family) view ($vi) window ($p) width ($wbytes) != ($WINDOW)" }
            $total = $total + $wbytes
            $blocks = ($blocks | append [$clean])
        }
        $bytes = $total
        $vw = ($vw | append [$blocks])
    }
    if $profile != null {
        if $bytes != $profile.bytes { fail $"($family) bytes ($bytes) != profile bytes" }
        if $profile.window != $WINDOW { fail "profile window width changed" }
    }
    for blk in ($vw | flatten) { for r in $blk { if $r.start + $r.len > $bytes { fail $"($family) run beyond the ($bytes) B body" } } }
    {family: $family n: $n windows: $wcount tail: $tail bytes: $bytes view_windows: $vw cohorts: $cohorts task: $task record_bytes: $declared plan_sha256: $sha}
}
def star-mask [cohorts:list] {
    let n = ($cohorts | length)
    mut masks = []
    for c in ($cohorts | uniq) {
        mut m = 0
        for i in 0..<$n { if ($cohorts | get $i) == $c { $m = ($m | bits or (1 | bits shl $i)) } }
        $masks = ($masks | append $m)
    }
    $masks
}
def load-covers [p:path] {
    let raw = (open --raw $p); let parsed = (try { $raw | from json } catch {|e| null })
    if $parsed == null {
        let rows = (try { $raw | lines | where {|l| ($l | str trim) != "" } | each {|l| $l | from json } } catch {|e| fail "covers.out is not json" })
        {envelope: null rows: $rows}
    } else if (is-list $parsed) {
        {envelope: null rows: $parsed}
    } else if ("rows" in ($parsed | columns)) {
        {envelope: $parsed rows: ($parsed | get rows)}
    } else { fail "covers.out is a json record without rows" }
}
def placement-pressure [placement:record weights:list view_windows:list n:int] {
    let peak = ($placement | get peak_bytes); let masks = ($placement | get masks)
    let m = ($masks | get (($masks | enumerate | where {|e| ($weights | get $e.item) == $peak } | get 0).index))
    let members = (mask-members $m $n); let pages = ($view_windows | get 0 | length)
    mut out = {mask: $m members: ($members | length) page: 0}
    mut best = 0
    for p in 0..<$pages {
        let rec = (page-parts $view_windows $members $p)
        if $rec.record > $best { $best = $rec.record } else { continue }
        let raw = (sum ($members | each {|i| sum ($view_windows | get $i | get $p | each {|r| $r.len}) }))
        $out = {mask: $m members: $rec.members page: $p payload: $rec.payload runs: $rec.runs refs: $rec.refs overhead: $rec.overhead record: $rec.record raw_payload: $raw sharing_ppm: (if $raw == 0 { 0 } else { $rec.payload * 1000000 // $raw })}
    }
    $out
}
def slot-metrics [family:string width:int minima:list weights:list first:any best:any n:int view_windows:list] {
    let kstar = (min-groups $minima $width)
    if $kstar == null {
        if $best != null { fail $"($family) slot ($width) claims a cover with no feasible partition" }
        if $first != null { fail $"($family) slot ($width) first fit claims a cover with no feasible partition" }
        let singleton = (max-of (0..($n - 1) | each {|i| $weights | get (1 | bits shl $i) }))
        {width: $width feasible: false groups: null best_peak: null first_fit_groups: null first_fit_peak: null payload: null runs: null refs: null members: null overhead: null slack: null fill_ppm: null singleton_peak: $singleton shortfall: ($singleton - $width)}
    } else {
        if $best == null { fail $"($family) slot ($width) has a feasible cover but commits none" }
        let peak = (check-placement $best $kstar $weights $n $width $"($family) slot ($width) best")
        let fit = (first-fit $n $weights $width)
        if ($first == null) != ($fit == null) { fail $"($family) slot ($width) first fit presence changed" }
        if $fit != null {
            if not (same-placement? $first $fit) { fail $"($family) slot ($width) first fit masks differ" }
            check-placement $first ($fit | get masks | length) $weights $n $width $"($family) slot ($width) first fit" | ignore
        }
        let pres = (placement-pressure $best $weights $view_windows $n)
        {width: $width feasible: true groups: $kstar best_peak: $peak first_fit_groups: (if $first == null { null } else { ($first | get masks | length) }) first_fit_peak: (if $first == null { null } else { $first | get peak_bytes }) payload: $pres.payload runs: $pres.runs refs: $pres.refs members: $pres.members overhead: $pres.overhead slack: ($width - $peak) fill_ppm: ($peak * 1000000 // $width)}
    }
}
export def covers [data:path] {
    let plans_dir = ($data | path join "plans")
    let covers_path = ($data | path join "covers.out")
    if not ($plans_dir | path exists) { fail "missing plans directory" }
    if not ($covers_path | path exists) { fail "missing covers.out" }
    let files = (ls $plans_dir | get name | each {|p| $p | path basename } | sort)
    let wanted = ($FAMILIES | each {|f| $"($f).json"} | sort)
    let missing = ($wanted | where {|w| not ($w in $files) })
    if ($missing | length) > 0 { fail $"missing plan files: ($missing | str join ', ')" }
    let extra = ($files | where {|f| ($f | str ends-with ".json") and not ($f in $wanted) })
    let profile_path = ($data | path join "profile.frozen.json")
    let profile = if ($profile_path | path exists) { load-json $profile_path } else { null }
    if $profile != null {
        if (req $profile schema "profile") != "qoredb-edge/study/v1" { fail "profile schema" }
        for pair in [[bodies 9] [bytes 100000] [window 4096] [guards 64] [locator 64]] {
            if (req $profile ($pair | get 0) "profile") != ($pair | get 1) { fail $"profile ($pair | get 0)" }
        }
        if (req $profile slots "profile") != $SLOTS { fail "profile slot grid changed" }
        if (req $profile families "profile") != $FAMILIES { fail "profile family order changed" }
        if (req $profile task "profile") != $TASK { fail "profile task changed" }
    }
    let want_task = if $profile != null { req $profile task "profile" } else { $TASK }
    let loaded = (load-covers $covers_path)
    let envelope = ($loaded | get envelope)
    let rows = ($loaded | get rows)
    if not (is-list $rows) or ($rows | length) != ($FAMILIES | length) { fail $"covers.out must hold ($FAMILIES | length) rows" }
    if $envelope != null {
        if (req $envelope schema "covers.out") != "qoredb-edge/covers/v1" { fail "covers.out schema changed" }
        if (req $envelope qualification_evidence "covers.out") != false { fail "covers.out claims qualification" }
        if $profile != null and (req $envelope plan_sha256 "covers.out") != (open --raw $profile_path | hash sha256) { fail "covers.out plan_sha256 changed" }
        let proto = ($data | path join "protocol.frozen.md")
        if ($proto | path exists) and (req $envelope protocol_sha256 "covers.out") != (open --raw $proto | hash sha256) { fail "covers.out protocol_sha256 changed" }
    }
    mut families = []
    for e in ($FAMILIES | enumerate) {
        let family = $e.item
        let path = ($plans_dir | path join $"($family).json"); let plan = (load-json $path)
        let sha = (open --raw $path | hash sha256)
        let shape = (check-plan $family $plan $sha $profile)
        if $shape.task != $want_task { fail $"($family) task ($shape.task | to json -r) != study task" }
        let weights = (all-weights $shape.view_windows $shape.cohorts); let parts = (partitions $shape.n $weights)
        let want = (expected-partitions $shape.cohorts)
        if $parts.seen != $want { fail $"($family) enumerated ($parts.seen) partitions, expected ($want)" }
        let minima = $parts.best; let single_peak = (max-of (0..($shape.n - 1) | each {|i| $weights | get (1 | bits shl $i) }))
        if ($minima | get ($shape.n - 1)) != $single_peak { fail $"($family) singleton minimum changed" }
        for k in 1..($shape.n - 1) {
            let a = ($minima | get $k)
            let b = ($minima | get ($k - 1))
            if $a >= 0 and $b >= 0 and $a > $b { fail $"($family) minima not monotone at ($k + 1)" }
        }
        let endpoint = ((1 | bits shl $shape.n) - 1)
        if ($shape.cohorts | uniq | length) == 1 {
            if ($minima | get 0) != ($weights | get $endpoint) { fail $"($family) single-group minimum changed" }
        } else if ($minima | get 0) >= 0 {
            fail $"($family) mixed-cohort single group became feasible"
        }
        let stars = (star-mask $shape.cohorts); let star_best = (max-of ($stars | each {|m| $weights | get $m }))
        let star_pres = (placement-pressure {masks: ($stars | where {|m| ($weights | get $m) == $star_best } | first 1) peak_bytes: $star_best} $weights $shape.view_windows $shape.n)
        let recipe = if $shape.n == 9 { check-recipe $family $shape } else { null }
        let row = ($rows | get $e.index)
        if not (is-record $row) { fail $"covers.out row ($e.index) is not a record" }
        for key in [family report slots] {
            if not ($key in ($row | columns)) { fail $"covers.out row ($e.index) misses ($key)" }
        }
        if (req $row family "row") != $family { fail $"covers.out row ($e.index) is not ($family)" }
        let report = (req $row report $"($family) report")
        keys-are $report [schema task plan_sha256 qualification_evidence record_bytes best first_fit frontier] $"($family) report"
        for pair in [[schema "qoredb-goals/edge-space-report/v1"] [task $shape.task] [plan_sha256 $sha] [qualification_evidence false] [record_bytes $RECORD_BYTES]] {
            if (req $report ($pair | get 0) "report") != ($pair | get 1) { fail $"($family) report ($pair | get 0) changed" }
        }
        let frontier = (req $report frontier "report")
        if not (is-list $frontier) or ($frontier | length) != $shape.n { fail $"($family) frontier length" }
        for f in ($frontier | enumerate) {
            let k = $f.index + 1
            let p = $f.item
            let m = ($minima | get $f.index)
            if $m < 0 {
                if $p != null { fail $"($family) frontier ($k) claims a mixed-cohort group" }
            } else {
                if $p == null { fail $"($family) frontier ($k) dropped a feasible group count" }
                check-placement $p $k $weights $shape.n 4294967295 $"($family) frontier ($k)" | ignore
                if ($p | get peak_bytes) != $m { fail $"($family) frontier ($k) peak ($p | get peak_bytes) != exact ($m)" }
            }
        }
        let best = (req $report best "report"); let first = (req $report first_fit "report")
        let kstar = (min-groups $minima $RECORD_BYTES)
        if $kstar == null {
            if $best != null { fail $"($family) best claims a cover at ($RECORD_BYTES)" }
        } else {
            if $best == null { fail $"($family) best dropped a feasible cover at ($RECORD_BYTES)" }
            check-placement $best $kstar $weights $shape.n $RECORD_BYTES $"($family) best" | ignore
            if not (same-placement? $best ($frontier | get ($kstar - 1))) { fail $"($family) best is not the committed frontier witness" }
        }
        let fit = (first-fit $shape.n $weights $RECORD_BYTES)
        if ($first == null) != ($fit == null) { fail $"($family) first fit presence changed" }
        if $fit != null and not (same-placement? $first $fit) { fail $"($family) first fit masks differ" }
        let slots = (req $row slots "row")
        if not (is-list $slots) or ($slots | length) != ($SLOTS | length) { fail $"($family) slots must hold ($SLOTS | length) widths" }
        mut metrics = []
        for s in ($SLOTS | enumerate) {
            let slot = ($slots | get $s.index)
            keys-are $slot [width best first_fit] $"($family) slot row"
            if (req $slot width "slot") != $s.item { fail $"($family) slot order at ($s.index)" }
            let sbest = (req $slot best "slot")
            let sfirst = (req $slot first_fit "slot")
            $metrics = ($metrics | append (slot-metrics $family $s.item $minima $weights $sfirst $sbest $shape.n $shape.view_windows))
            if $s.item == $RECORD_BYTES and not (same-placement? $sbest $best) { fail $"($family) slot ($s.item) best differs from the report" }
            if $s.item == $RECORD_BYTES and not (same-placement? $sfirst $first) { fail $"($family) slot ($s.item) first fit differs from the report" }
        }
        if $first != null and $kstar != null and (($first | get masks | length) < $kstar) { fail $"($family) first fit beats the exact minimum" }
        $families = ($families | append {
            family: $family plan_sha256: $sha views: $shape.n windows: $shape.windows bytes: $shape.bytes cohorts: $shape.cohorts recipe_runs: $recipe
            masks_feasible: (($weights | skip 1 | where {|w| $w >= 0 } | length)) partitions: $parts.seen singleton_peak: $single_peak minima: $minima star: $star_pres slots: $metrics
        })
    }
    {
        schema: "qoredb-edge/covers-check/v1"
        ok: true
        headers: {
            plan_schema: "qoredb-goals/edge-space/v1" report_schema: "qoredb-goals/edge-space-report/v1"
            task: $want_task record_bytes: $RECORD_BYTES guard: $GUARD proof: $PROOF header: $HEADER fixed: $FIXED
            member: $MEMBER run: $RUN window: $WINDOW slots: $SLOTS families: $FAMILIES partitions_bell9: ($BELL | get 9)
            infeasible_sentinel: -1 extra_plan_files: $extra covers_sha256: (open --raw $covers_path | hash sha256)
            covers_schema: (if $envelope == null { null } else { $envelope | get schema }) plan_set_sha256: (if $envelope == null { null } else { $envelope | get plan_sha256 })
        }
        families: $families
        totals: {families: ($families | length) slots: (($families | length) * ($SLOTS | length)) placements: (($families | length) * (2 + 2 * ($SLOTS | length)))}
    }
}
