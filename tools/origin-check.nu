#!/usr/bin/env nu
# Independent reconstruction from outage unions, not the Rust recurrence.

const SPACE_SCHEMA = "qoredb-goals/release-space/v1"
const REPORT_SCHEMA = "qoredb-goals/release-report/v1"
const CHECK_SCHEMA = "qoredb-goals/origin-check/v1"
const INF = 1000000
const MAX_MARKS = 12
const TOP_FIELDS = ["schema" "task" "plan_sha256" "qualification_evidence" "recovery_positions" "required_positions" "layouts"]
const LAYOUT_FIELDS = ["name" "marks" "quorum" "losses" "release" "count_only" "healthy" "guaranteed" "count_guaranteed" "meets" "chain" "trade" "worst_gap"]

def fail [msg] { error make {msg: $msg} }
def pow2 [b] { 1 bit-shl $b }
def min2 [a, b] { if $a < $b { $a } else { $b } }
def is-int [v] { ($v | describe) == "int" }
def is-bool [v] { ($v | describe) == "bool" }
def is-list [v] { let d = ($v | describe); ($d | str starts-with "list") or ($d | str starts-with "table") }
def is-record [v] { ($v | describe) | str starts-with "record" }

def popcounts [n: int] {
  mut t = [0]
  for _ in 0..<$n { $t = $t ++ ($t | each {|v| $v + 1 } ) }
  $t
}

def bits-of [mask: int, n: int] {
  0..<$n | each {|b| if (($mask bit-and (pow2 $b)) > 0) { pow2 $b } else { 0 } } | where {|x| $x > 0 }
}

# Distances to unions of outages; -1 means unreachable.
def union-dists [masks: list, n: int] {
  let size = (pow2 $n)
  mut dist = (0..<$size | each {|_| -1 })
  mut frontier = [0]
  mut depth = 0
  $dist = ($dist | update 0 0)
  while (($frontier | length) > 0) and ($depth < $n) {
    $depth = $depth + 1
    let d = $depth
    let cands = ($frontier | each {|u| $masks | each {|l| $u bit-or $l } } | flatten | uniq)
    let cur = $dist
    let fresh = ($cands | where {|c| ($cur | get $c) < 0 })
    if (($fresh | length) == 0) { break }
    $dist = ($fresh | reduce --fold $cur {|c, acc| $acc | update $c $d })
    $frontier = $fresh
  }
  $dist
}

def release-table [n: int, quorum: int, masks: list, cap: int] {
  let size = (pow2 $n)
  let full = ($size - 1)
  let pc = (popcounts $n)
  let ud = (union-dists $masks $n)
  let cover0 = (0..<$size | each {|m| let v = ($ud | get $m); if $v < 0 { $INF } else { $v } })
  let cover = (0..<$n | reduce --fold $cover0 {|b, acc|
      let bit = (pow2 $b)
      0..<$size | each {|m| min2 ($acc | get $m) ($acc | get ($m bit-or $bit)) }
  })
  let children = (0..<$size | each {|m|
      (0..<$n | where {|b| ($m bit-and (pow2 $b)) > 0 } | each {|b| $m - (pow2 $b) })
  })
  let levels = (if $quorum <= 1 { [] } else { 1..($quorum - 1) | each {|x| $x } })
  let dists = ($levels | reduce --fold $cover {|_, prev|
      0..<$size | each {|m|
        let self = ($prev | get $m)
        (($children | get $m) | reduce --fold $self {|c, acc| min2 $acc ($prev | get $c) })
      }
  })
  let bad = (0..<$size | where {|m| ($pc | get $m) >= $quorum and ($dists | get $m) >= $INF })
  if (($bad | length) > 0) { fail $"plan: survivor set ($bad | first) cannot be cut below quorum=($quorum)" }
  {pc: $pc, full: $full, release: (0..<$size | each {|m| if ($pc | get $m) < $quorum { 0 } else { $cap * ($dists | get $m) } })}
}

def count-table [n: int, quorum: int, max_card: int, cap: int] {
  let size = (pow2 $n)
  let pc = (popcounts $n)
  0..<$size | each {|m|
    let over = (($pc | get $m) - ($quorum - 1))
    if $over <= 0 { 0 } else { ((($over + $max_card - 1) // $max_card) * $cap) }
  }
}

def worst-gap [release: list, comps: list, pc: list, quorum: int] {
  mut best = 0
  for m in 0..<($release | length) {
    if ($pc | get $m) >= $quorum {
      let here = ($release | get $m)
      for c in $comps {
        let g = ($here - ($release | get ($m bit-and $c)))
        if $g > $best { $best = $g }
      }
    }
  }
  $best
}

def shortest-chain [full: int, losses: list, quorum: int, pc: list, limit: int] {
  mut layer = [{s: $full, path: []}]
  mut depth = 0
  while $depth <= $limit {
    let hit = ($layer | where {|x| ($pc | get $x.s) < $quorum } | first)
    if $hit != null { return $hit.path }
    let nxt = ($layer | each {|x|
        $losses | each {|l|
          let s2 = ($x.s bit-and ($full bit-xor $l))
          if $s2 == $x.s { null } else { {s: $s2, path: ($x.path | append $l)} }
        }
      } | flatten | where {|y| $y != null } | uniq-by s)
    $layer = $nxt
    $depth = $depth + 1
    if (($layer | length) == 0) { break }
  }
  null
}

# Equal total incidence rules out even unequal witness weights.
def trade-search [n: int, comps: list, release: list, guaranteed: int] {
  let highs = ($comps | uniq | where {|h| ($release | get $h) >= $guaranteed })
  if (($highs | length) < 2) { return null }
  let width = ($highs | length)
  let pairs = (0..<$width | each {|i|
      0..<$width | each {|j| if $j > $i { [$i $j] } else { null } }
    } | flatten | where {|p| $p != null })
  let found = ($pairs | each {|p|
      let h1 = ($highs | get ($p | get 0))
      let h2 = ($highs | get ($p | get 1))
      let both = ($h1 bit-and $h2)
      let only = ($h1 bit-xor $h2)
      let bits = (bits-of $only $n)
      let count = ($bits | length)
      0..<(pow2 $count) | each {|t|
        let sub = ($bits | enumerate | reduce --fold 0 {|it, acc| if (($t bit-and (pow2 $it.index)) > 0) { $acc + $it.item } else { $acc } })
        let l1 = ($both bit-or $sub)
        let l2 = ($both bit-or ($only bit-xor $sub))
        if (($release | get $l1) < $guaranteed) and (($release | get $l2) < $guaranteed) {
          {high: [$h1 $h2], low: [$l1 $l2]}
        } else { null }
      } | where {|x| $x != null } | first
    } | where {|x| $x != null })
  if (($found | length) == 0) { null } else { $found | first }
}

def expected-layout [plan_lay: record, cap: int, required: int] {
  let n = $plan_lay.marks
  let q = $plan_lay.quorum
  let losses = $plan_lay.losses
  let table = (release-table $n $q $losses $cap)
  let size = (pow2 $n)
  let full = ($size - 1)
  let comps = ($losses | each {|l| $full bit-xor $l })
  let max_card = ($losses | each {|l| $table.pc | get $l } | math max)
  let count = (count-table $n $q $max_card $cap)
  let guaranteed = ($comps | each {|m| $table.release | get $m } | math min)
  let chain = (shortest-chain $full $losses $q $table.pc ($n + 1))
  if $chain == null { fail $"plan: layout ($plan_lay.name) has no deletion chain below quorum" }
  {
    name: $plan_lay.name, marks: $n, quorum: $q, losses: $losses, release: $table.release,
    count_only: $count, healthy: ($table.release | get $full), guaranteed: $guaranteed,
    count_guaranteed: ($comps | each {|m| $count | get $m } | math min), meets: ($guaranteed >= $required),
    chain: $chain, trade: (trade-search $n $comps $table.release $guaranteed),
    worst_gap: (worst-gap $table.release $comps $table.pc $q)
  }
}

def required-positions [plan: record] {
  let numerator = ($plan.payload_bytes_per_second * $plan.cycle_us * 100)
  let denominator = ($plan.useful_bytes_per_position * 1000000 * (100 - $plan.reserve_percent))
  if $denominator <= 0 { fail "plan: non-positive position budget" }
  (($numerator + $denominator - 1) // $denominator)
}

def check-plan [plan] {
  if not (is-record $plan) { fail "plan: not a JSON object" }
  if $plan.schema != $SPACE_SCHEMA { fail $"plan: schema is not ($SPACE_SCHEMA)" }
  for k in ["task" "recovery_positions" "payload_bytes_per_second" "useful_bytes_per_position" "reserve_percent" "cycle_us" "layouts"] {
    if not ($k in ($plan | columns)) { fail $"plan: missing field ($k)" }
  }
  if not (is-record $plan.task) { fail "plan: task is not an object" }
  for k in ["recovery_positions" "payload_bytes_per_second" "useful_bytes_per_position" "reserve_percent" "cycle_us"] {
    if not (is-int ($plan | get $k)) { fail $"plan: ($k) is not an integer" }
  }
  if $plan.recovery_positions not-in 1..1000000 { fail "plan: invalid recovery cap" }
  if $plan.payload_bytes_per_second <= 0 { fail "plan: payload_bytes_per_second must be positive" }
  if $plan.useful_bytes_per_position <= 0 { fail "plan: useful_bytes_per_position must be positive" }
  if $plan.cycle_us <= 0 { fail "plan: cycle_us must be positive" }
  if $plan.reserve_percent < 0 or $plan.reserve_percent >= 100 { fail "plan: reserve_percent out of range" }
  if not (is-list $plan.layouts) { fail "plan: layouts is not a list" }
  if ($plan.layouts | length) not-in 1..16 { fail "plan: invalid layout count" }
  if ($plan.layouts | get name | uniq | length) != ($plan.layouts | length) { fail "plan: duplicate layout" }
  for lay in $plan.layouts {
    let nm = (if ("name" in ($lay | columns)) { $lay.name } else { "?" })
    for k in ["name" "marks" "quorum" "losses"] {
      if not ($k in ($lay | columns)) { fail $"plan: layout ($nm) missing field ($k)" }
    }
    if not (is-int $lay.marks) { fail $"plan: layout ($nm) marks is not an integer" }
    if not (is-int $lay.quorum) { fail $"plan: layout ($nm) quorum is not an integer" }
    if $lay.marks < 3 or $lay.marks > $MAX_MARKS { fail $"plan: layout ($nm) marks outside 3..($MAX_MARKS)" }
    if 2 * $lay.quorum <= $lay.marks or $lay.quorum > $lay.marks { fail $"plan: layout ($nm) needs a majority" }
    if not (is-list $lay.losses) { fail $"plan: layout ($nm) losses is not a list" }
    if ($lay.losses | length) not-in 1..64 { fail $"plan: layout ($nm) invalid loss count" }
    let size = (pow2 $lay.marks)
    let pc = (popcounts $lay.marks)
    mut all = 0
    for l in $lay.losses {
      if not (is-int $l) { fail $"plan: layout ($nm) has a non-integer loss mask" }
      if $l <= 0 or $l >= $size { fail $"plan: layout ($nm) loss mask ($l) outside the witness range" }
      if ($pc | get $l) >= $lay.quorum { fail "plan: hidden quorum" }
      if ($lay.losses | any {|m| $m != $l and ($l bit-and $m) == $l}) { fail "plan: nonmaximal mask" }
      $all = ($all bit-or $l)
    }
    if $all != $size - 1 { fail "plan: unpriced witness" }
    if (($lay.losses | uniq | length) != ($lay.losses | length)) { fail $"plan: layout ($nm) repeats a loss mask" }
  }
}

def expected-report [plan: record, sha: string] {
  let required = (required-positions $plan)
  let cap = $plan.recovery_positions
  {
    schema: $REPORT_SCHEMA,
    task: $plan.task,
    plan_sha256: $sha,
    qualification_evidence: false,
    recovery_positions: $cap,
    required_positions: $required,
    layouts: ($plan.layouts | each {|l| expected-layout $l $cap $required })
  }
}

def check-table-shape [name: string, field: string, want_len: int, got] {
  if not (is-list $got) { fail $"layout ($name): ($field) is not a list" }
  if not (($got | all {|v| is-int $v })) { fail $"layout ($name): ($field) contains a non-integer entry" }
  if ($got | length) != $want_len {
    fail $"layout ($name): ($field) has ($got | length) entries, expected ($want_len)"
  }
}

def check-table-values [name: string, field: string, want: list, got] {
  let diffs = (0..<($want | length) | where {|i| ($got | get $i) != ($want | get $i) })
  if (($diffs | length) > 0) {
    let i = ($diffs | first)
    fail $"layout ($name): ($field)[($i)] is ($got | get $i), independently computed ($want | get $i)"
  }
}

# Check the release axioms before comparing table entries.
def release-axioms [name: string, table: list, pc: list, quorum: int, comps: list, cap: int, n: int] {
  let size = (pow2 $n)
  let below = (0..<$size | where {|m| ($pc | get $m) < $quorum and ($table | get $m) != 0 })
  if (($below | length) > 0) { fail $"layout ($name): release is not zero below quorum at S=($below | first)" }
  let negative = (0..<$size | where {|m| ($table | get $m) < 0 })
  if (($negative | length) > 0) { fail $"layout ($name): release is negative at S=($negative | first)" }
  let rising = (0..<$size | where {|m|
      ((0..<$n | each {|b| $b }) | any {|b|
        (($m bit-and (pow2 $b)) == 0) and (($table | get $m) > ($table | get ($m bit-or (pow2 $b))))
      })
    })
  if (($rising | length) > 0) { fail $"layout ($name): release is not monotone at S=($rising | first)" }
  let wide = (0..<$size | where {|m|
      ($comps | any {|c| (($table | get $m) - ($table | get ($m bit-and $c))) > $cap })
    })
  if (($wide | length) > 0) { fail $"layout ($name): release drops by more than recovery_positions at S=($wide | first)" }
}

def check-scalar [name: string, field: string, want, got] {
  if $want != $got {
    fail $"layout ($name): ($field) is ($got), independently computed ($want)"
  }
}

def check-int-field [name: string, field: string, got] {
  if not (is-int $got) { fail $"layout ($name): ($field) is not an integer" }
}

def check-chain [name: string, got, losses: list, quorum: int, full: int, pc: list, cap: int, healthy: int, want_len: int] {
  if not (is-list $got) { fail $"layout ($name): chain is not a list" }
  if not (($got | all {|v| is-int $v })) { fail $"layout ($name): chain contains a non-integer entry" }
  if (($got | length) == 0) { fail $"layout ($name): chain is empty" }
  let foreign = ($got | where {|c| not ($c in $losses) })
  if (($foreign | length) > 0) { fail $"layout ($name): chain entry ($foreign | first) is not an allowed loss mask" }
  mut s = $full
  for c in $got { $s = ($s bit-and ($full bit-xor $c)) }
  if ($pc | get $s) >= $quorum { fail $"layout ($name): chain does not leave a subquorum survivor set" }
  if ($got | length) != $want_len { fail $"layout ($name): chain has ($got | length) deletions, shortest is ($want_len)" }
  if $healthy != (($got | length) * $cap) { fail $"layout ($name): healthy width is not chain length * recovery_positions" }
}

def check-trade [name: string, got, n: int, comps: list, release: list, guaranteed: int] {
  if $got == null { return }
  if not (is-record $got) { fail $"layout ($name): trade is not an object" }
  let keys = ($got | columns | sort)
  if $keys != ["high" "low"] { fail $"layout ($name): trade keys are not exactly high and low" }
  for side in ["high" "low"] {
    let pair = ($got | get $side)
    if not (is-list $pair) { fail $"layout ($name): trade.($side) is not a list" }
    if ($pair | length) != 2 { fail $"layout ($name): trade.($side) does not hold exactly two masks" }
    if not (($pair | all {|v| is-int $v })) { fail $"layout ($name): trade.($side) contains a non-integer mask" }
    let bad = ($pair | where {|m| $m < 0 or $m >= (pow2 $n) })
    if (($bad | length) > 0) { fail $"layout ($name): trade.($side) mask ($bad | first) is outside the witness range" }
  }
  let high = ($got.high)
  let low = ($got.low)
  for h in $high {
    if not ($h in $comps) { fail $"layout ($name): trade high mask ($h) is not the complement of a maximal loss" }
    if ($release | get $h) < $guaranteed { fail $"layout ($name): trade high mask ($h) is below the guaranteed width" }
  }
  for l in $low {
    if ($release | get $l) >= $guaranteed { fail $"layout ($name): trade low mask ($l) is not below the guaranteed width" }
  }
  for b in 0..<$n {
    let bit = (pow2 $b)
    let in_high = ($high | where {|m| ($m bit-and $bit) > 0 } | length)
    let in_low = ($low | where {|m| ($m bit-and $bit) > 0 } | length)
    if $in_high != $in_low { fail $"layout ($name): trade is unbalanced on witness ($b + 1)" }
  }
}

def verify-layout [rep, exp: record, cap: int] {
  let name = $exp.name
  if not (is-record $rep) { fail $"layout index for ($name): entry is not an object" }
  for k in $LAYOUT_FIELDS { if not ($k in ($rep | columns)) { fail $"layout ($name): missing field ($k)" } }
  let extra = ($rep | columns | where {|c| not ($c in $LAYOUT_FIELDS) })
  if (($extra | length) > 0) { fail $"layout ($name): extraneous field ($extra | first)" }
  let n = $exp.marks
  let size = (pow2 $n)
  let full = ($size - 1)
  let pc = (popcounts $n)
  let comps = ($exp.losses | each {|l| $full bit-xor $l })
  check-scalar $name "name" $exp.name $rep.name
  for f in ["marks" "quorum" "healthy" "guaranteed" "count_guaranteed" "worst_gap"] {
    check-int-field $name $f ($rep | get $f)
  }
  check-scalar $name "marks" $exp.marks $rep.marks
  check-scalar $name "quorum" $exp.quorum $rep.quorum
  check-table-shape $name "losses" ($exp.losses | length) $rep.losses
  check-table-values $name "losses" $exp.losses $rep.losses
  check-table-shape $name "release" $size $rep.release
  release-axioms $name $rep.release $pc $exp.quorum $comps $cap $n
  check-table-values $name "release" $exp.release $rep.release
  check-table-shape $name "count_only" $size $rep.count_only
  check-table-values $name "count_only" $exp.count_only $rep.count_only
  check-scalar $name "healthy" $exp.healthy $rep.healthy
  check-scalar $name "guaranteed" $exp.guaranteed $rep.guaranteed
  check-scalar $name "count_guaranteed" $exp.count_guaranteed $rep.count_guaranteed
  if not (is-bool $rep.meets) { fail $"layout ($name): meets is not a boolean" }
  check-scalar $name "meets" $exp.meets $rep.meets
  check-scalar $name "worst_gap" $exp.worst_gap $rep.worst_gap
  check-chain $name $rep.chain $exp.losses $exp.quorum $full $pc $cap $exp.healthy ($exp.chain | length)
  check-trade $name $rep.trade $n $comps $exp.release $exp.guaranteed
  if $rep.trade == null and $exp.trade != null {
    fail $"layout ($name): an equal-incidence trade exists but trade is null"
  }
}

export def verify-data [plan, plan_bytes: string, report, report_bytes: string] {
  check-plan $plan
  let sha = ($plan_bytes | hash sha256)
  if not (is-record $report) { fail "report: not a JSON object" }
  let missing = ($TOP_FIELDS | where {|k| not ($k in ($report | columns)) })
  if (($missing | length) > 0) { fail $"report: missing field ($missing | first)" }
  let extra = ($report | columns | where {|c| not ($c in $TOP_FIELDS) })
  if (($extra | length) > 0) { fail $"report: extraneous field ($extra | first)" }
  if not (is-record $report.task) { fail "report: task is not an object" }
  if not (is-int $report.recovery_positions) { fail "report: recovery_positions is not an integer" }
  if not (is-int $report.required_positions) { fail "report: required_positions is not an integer" }
  if not (is-list $report.layouts) { fail "report: layouts is not a list" }
  if $report.schema != $REPORT_SCHEMA { fail $"report: schema is not ($REPORT_SCHEMA)" }
  if $report.plan_sha256 != $sha { fail "report: plan_sha256 does not match the SHA-256 of the plan bytes" }
  if $report.task != $plan.task { fail "report: task is not plan.task" }
  if $report.qualification_evidence != false { fail "report: qualification_evidence must be false" }
  if $report.recovery_positions != $plan.recovery_positions { fail "report: recovery_positions is not the plan value" }
  let required = (required-positions $plan)
  if $report.required_positions != $required { fail $"report: required_positions is ($report.required_positions), computed ($required)" }
  if ($report.layouts | length) != ($plan.layouts | length) { fail $"report: ($report.layouts | length) layouts, plan has ($plan.layouts | length)" }
  let cap = $plan.recovery_positions
  let exp = (expected-report $plan $sha)
  for i in 0..<($plan.layouts | length) {
    verify-layout ($report.layouts | get $i) ($exp.layouts | get $i) $cap
  }
  {
    schema: $CHECK_SCHEMA,
    verified: true,
    plan_sha256: $sha,
    report_sha256: ($report_bytes | hash sha256),
    required_positions: $required,
    passing: ($report.layouts | where {|l| $l.meets } | each {|l| $l.name }),
    layouts: ($report.layouts | each {|l|
      {name: $l.name, healthy: $l.healthy, guaranteed: $l.guaranteed, count_guaranteed: $l.count_guaranteed,
       meets: $l.meets, trade: ($l.trade != null), worst_gap: $l.worst_gap, chain_length: ($l.chain | length)}
    })
  }
}

def with-layout [report: record, name: string, f: closure] {
  $report | update layouts {|row| $row.layouts | each {|l| if $l.name == $name { do $f $l } else { $l } } }
}

def swap-layouts [report: record, i: int, j: int] {
  $report | update layouts {|row| $row.layouts | enumerate | each {|it|
      if $it.index == $i { $row.layouts | get $j } else if $it.index == $j { $row.layouts | get $i } else { $it.item }
    }
  }
}

def run-control [name: string, expect: string, plan: record, plan_bytes: string, report: record] {
  let bytes = ($report | to json -r)
  let got = (try {
      verify-data $plan $plan_bytes ($bytes | from json) $bytes | ignore
      "accept"
    } catch {|_| "reject" })
  {control: $name, expected: $expect, got: $got, ok: ($got == $expect)}
}

def controls [plan_path: string] {
  let plan_bytes = (open --raw $plan_path)
  let plan = ($plan_bytes | from json)
  check-plan $plan
  let sha = ($plan_bytes | hash sha256)
  let base = (expected-report $plan $sha)
  let mutated_bytes = ($plan_bytes | str replace "100000000" "100000001")
  let results = [
    (run-control "baseline" "accept" $plan $plan_bytes $base)
    (run-control "release-entry" "reject" $plan $plan_bytes (with-layout $base "three" {|l| $l | update release {|row| $row.release | update 7 (($row.release | get 7) - 8) } }))
    (run-control "count-only-entry" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| let idx = $l.marks; $l | update count_only {|row| $row.count_only | update $idx (($row.count_only | get $idx) + 8) } }))
    (run-control "reordered-layouts" "reject" $plan $plan_bytes (swap-layouts $base 0 1))
    (run-control "dropped-layout" "reject" $plan $plan_bytes ($base | update layouts {|row| $row.layouts | take (($row.layouts | length) - 1) }))
    (run-control "counterfeited-meets" "reject" $plan $plan_bytes (with-layout $base "three" {|l| $l | update meets true }))
    (run-control "understated-meets" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update meets false }))
    (run-control "counterfeited-qualification" "reject" $plan $plan_bytes ($base | update qualification_evidence true))
    (run-control "missing-table-value" "reject" $plan $plan_bytes (with-layout $base "eleven-lines" {|l| $l | update release {|row| $row.release | first (($row.release | length) - 1) } }))
    (run-control "extra-table-value" "reject" $plan $plan_bytes (with-layout $base "eleven-lines" {|l| $l | update release {|row| $row.release | append 0 } }))
    (run-control "absent-trade" "reject" $plan $plan_bytes (with-layout $base "eleven-lines" {|l| $l | update trade null }))
    (run-control "fake-trade-masks" "reject" $plan $plan_bytes (with-layout $base "eleven-lines" {|l| $l | update trade {high: [0 0], low: [1 2]} }))
    (run-control "unbalanced-trade" "reject" $plan $plan_bytes (with-layout $base "eleven-lines" {|l| $l | update trade {high: ($l.trade.high), low: [($l.trade.low | get 0) ($l.trade.low | get 0)]} }))
    (run-control "tampered-plan-sha" "reject" $plan $plan_bytes ($base | update plan_sha256 {|row| $"0($row.plan_sha256 | str substring 1..)" }))
    (run-control "reserialized-plan-sha" "reject" $plan $plan_bytes ($base | update plan_sha256 ($plan | to json -r | hash sha256)))
    (run-control "trimmed-plan-sha" "reject" $plan $plan_bytes ($base | update plan_sha256 ($plan_bytes | str trim | hash sha256)))
    (run-control "tampered-plan-bytes" "reject" ($mutated_bytes | from json) $mutated_bytes $base)
    (run-control "tampered-task" "reject" $plan $plan_bytes ($base | update task {|row| $row.task | update task "qoredb.other" }))
    (run-control "tampered-recovery-positions" "reject" $plan $plan_bytes ($base | update recovery_positions (($plan.recovery_positions) + 1)))
    (run-control "tampered-required-positions" "reject" $plan $plan_bytes ($base | update required_positions (($base.required_positions) + 1)))
    (run-control "tampered-guaranteed" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update guaranteed (($l.guaranteed) + 8) }))
    (run-control "tampered-count-guaranteed" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update count_guaranteed (($l.count_guaranteed) + 8) }))
    (run-control "tampered-worst-gap" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update worst_gap 0 }))
    (run-control "non-shortest-chain" "reject" $plan $plan_bytes (with-layout $base "three" {|l| $l | update chain {|row| $row.chain | prepend ($row.chain | first) } }))
    (run-control "foreign-chain-entry" "reject" $plan $plan_bytes (with-layout $base "three" {|l| $l | update chain [7 7] }))
    (run-control "tampered-quorum" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update quorum 4 }))
    (run-control "reordered-losses" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update losses {|row| $row.losses | reverse } }))
    (run-control "extraneous-field" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | upsert extra true }))
    (run-control "missing-field" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | reject worst_gap }))
    (run-control "extraneous-top-field" "reject" $plan $plan_bytes ($base | upsert note "x"))
    (run-control "float-position-count" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update healthy {|row| $row.healthy * 1.0 } }))
    (run-control "non-monotone-release" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update release {|row| $row.release | update 510 48 } }))
    (run-control "over-wide-drop" "reject" $plan $plan_bytes (with-layout $base "nine" {|l| $l | update release {|row| $row.release | update 511 56 } }))
    (run-control "alternate-shortest-chain" "accept" $plan $plan_bytes (with-layout $base "five" {|l| $l | update chain [2 1 4] }))
    (run-control "permuted-trade" "accept" $plan $plan_bytes (with-layout $base "eleven-lines" {|l| $l | update trade {high: [($l.trade.high | get 1) ($l.trade.high | get 0)], low: ($l.trade.low)} }))
  ]
  let bad = ($results | where {|r| not $r.ok })
  {
    schema: $CHECK_SCHEMA,
    controls: $results,
    passed: (($results | length) - ($bad | length)),
    failed: ($bad | length),
    ok: (($bad | length) == 0)
  }
}

def main [plan?: path, report?: path, --controls(-c), --expected(-e)] {
  if $controls {
    let plan_path = (if $plan == null {
        $env.FILE_PWD | path join ".." "docs" "research" "origin-plan.json"
      } else { $plan })
    let summary = (controls $plan_path)
    print ($summary | to json -r)
    if not $summary.ok { fail $"controls: ($summary.failed) of ($summary.controls | length) tamper checks did not behave as declared" }
  } else if $expected {
    if $plan == null { fail "usage: nu tools/origin-check.nu --expected PLAN" }
    let plan_bytes = (open --raw $plan)
    let plan = (try { $plan_bytes | from json } catch {|_| fail "plan: not valid JSON" })
    check-plan $plan
    print ((expected-report $plan ($plan_bytes | hash sha256)) | to json -r)
  } else {
    if $plan == null or $report == null {
      fail "usage: nu tools/origin-check.nu PLAN REPORT | nu tools/origin-check.nu --controls [PLAN] | nu tools/origin-check.nu --expected PLAN"
    }
    let plan_bytes = (open --raw $plan)
    let plan = (try { $plan_bytes | from json } catch {|_| fail "plan: not valid JSON" })
    let report_bytes = (open --raw $report)
    let report = (try { $report_bytes | from json } catch {|_| fail "report: not valid JSON" })
    let receipt = (verify-data $plan $plan_bytes $report $report_bytes)
    print ($receipt | to json -r)
  }
}
