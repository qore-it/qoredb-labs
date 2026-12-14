# Rebuild the minimum routing subset and test every changed interval.

export const BAND: int = 9
export const KEYS: int = 16
export const PATHS: int = 64
export const PAGE: int = 4096

export def band [pos: int] { ($pos - 1) // $BAND }

# (run, branch, slot) of a one-based local path position.
export def location [branch: int, pos: int] {
  let g = ($pos - 1) // $BAND
  if $g == 0 {
    { run: 0, branch: 0, slot: (($pos - 1) mod $BAND) }
  } else {
    { run: ($g - (if $branch == 0 { 0 } else { 1 })), branch: $branch, slot: (($pos - 1) mod $BAND) }
  }
}

export def path_len [branch: int, runs: int] {
  $BAND * ($runs + (if $branch == 0 { 0 } else { 1 }))
}

export def clocks [shape: string, key: int, branch: int, runs: int] {
  let n = (path_len $branch $runs)
  if $n == 0 { return [] }
  1..$n | each {|p|
    let b = if $p <= $BAND { 0 } else { $branch }
    let stamp = (match $shape {
      "Forward" => (3 * $p)
      "Weave" => (256 * (($p - 1) mod $BAND) + (($p - 1) // $BAND))
      "Corrections" if $key == 0 and $p <= 18 => (500 + $p)
      "Corrections" if $key == 0 and $p == 19 => (2 + $b)
      "Corrections" => ((149 * $p + 53 * $key + 29 * $b) mod 997)
      "Ties" => (5 * (($p + 2 * $key + $b) mod 5))
      _ => (error make {msg: $"unknown weave shape ($shape)"})
    })
    $stamp * 1_000_003
  }
}

# First index whose value is >= v in a sorted list.
export def lb [xs: list, v: int] {
  mut lo = 0
  mut hi = ($xs | length)
  while $lo < $hi {
    let mid = (($lo + $hi) // 2)
    if ($xs | get $mid) < $v { $lo = $mid + 1 } else { $hi = $mid }
  }
  $lo
}

def at [xs: list, i: int, fallback: any] {
  if $i >= 0 and $i < ($xs | length) { $xs | get $i } else { $fallback }
}

# Index of the greatest clock not above t in a sorted distinct clock list.
export def pred_index [ts: list, t: int] {
  let i = (lb $ts $t)
  if $i < ($ts | length) and ($ts | get $i) == $t { $i } else { $i - 1 }
}

# Winning band of the retained map at bound t.
export def owner_band [ts: list, ps: list, t: int] {
  let i = (pred_index $ts $t)
  if $i < 0 { null } else { band ($ps | get $i) }
}

def w_add [w: list, t: int] {
  let i = (lb $w $t)
  if $i < ($w | length) and ($w | get $i) == $t { $w } else { $w | insert $i $t }
}

def w_del [w: list, t: int] {
  let i = (lb $w $t)
  if $i < ($w | length) and ($w | get $i) == $t {
    ($w | take $i) ++ ($w | skip ($i + 1))
  } else {
    $w
  }
}

# Cells: one below the smallest clock, then the end of every run of equal clocks.
export def cells [times: list<int>] {
  mut out = [-1]
  let sorted = ($times | sort)
  let n = ($sorted | length)
  mut i = 0
  while $i < $n {
    if $i + 1 == $n or ($sorted | get ($i + 1)) != ($sorted | get $i) {
      $out = ($out | append ($sorted | get $i))
    }
    $i = $i + 1
  }
  $out
}

# Only the inserted point and its successor can change the routing map.
export def marks [times: list<int>] {
  let n = ($times | length)
  mut ft = []
  mut fp = []
  mut kt = []
  mut kp = []
  mut chg = []
  mut out = []
  mut viol = 0
  mut first = { kind: "none" }
  mut checks = 0
  mut p = 0
  while $p < $n {
    $p = $p + 1
    let t = ($times | get ($p - 1))
    let b = (band $p)
    let before = (owner_band $ft $fp $t)
    let changed = (if $before == null { true } else { $before != $b })
    let ins = (lb $ft $t)
    let dup = ($ins < ($ft | length) and ($ft | get $ins) == $t)
    let pre_nxt = (if $dup { $ins + 1 } else { $ins })
    let pre_next_t = (at $ft $pre_nxt null)
    let pre_next_chg = (if $pre_next_t == null {
      false
    } else if $pre_nxt == 0 {
      true
    } else {
      (band ($fp | get $pre_nxt)) != (band ($fp | get ($pre_nxt - 1)))
    })
    let pre_t_chg = (if not $dup {
      false
    } else if $ins == 0 {
      true
    } else {
      (band ($fp | get $ins)) != (band ($fp | get ($ins - 1)))
    })
    # unrestricted map update
    if $dup {
      $fp = ($fp | update $ins $p)
    } else {
      $ft = ($ft | insert $ins $t)
      $fp = ($fp | insert $ins $p)
    }
    let next_t = (at $ft ($ins + 1) null)
    let next_chg = (if $next_t == null { false } else { (band ($fp | get ($ins + 1))) != $b })
    let t_chg = (if $ins == 0 { true } else { $b != (band ($fp | get ($ins - 1))) })
    if $pre_t_chg and not $t_chg { $chg = (w_del $chg $t) }
    if (not $pre_t_chg) and $t_chg { $chg = (w_add $chg $t) }
    if $pre_next_chg and $next_t != null and not $next_chg { $chg = (w_del $chg $pre_next_t) }
    if (not $pre_next_chg) and $next_chg { $chg = (w_add $chg $next_t) }
    # retained map update
    mut added = []
    if $changed {
      $out = ($out | append { introduced_at: $p, position: $p, time: $t })
      let ki = (lb $kt $t)
      if $ki < ($kt | length) and ($kt | get $ki) == $t {
        $kp = ($kp | update $ki $p)
      } else {
        $kt = ($kt | insert $ki $t)
        $kp = ($kp | insert $ki $p)
      }
      $added = ($added | append $t)
      if ($ins + 1) < ($ft | length) {
        let st = ($ft | get ($ins + 1))
        let sp = ($fp | get ($ins + 1))
        if (owner_band $kt $kp $st) != (band $sp) {
          $out = ($out | append { introduced_at: $p, position: $sp, time: $st })
          let ji = (lb $kt $st)
          if $ji < ($kt | length) and ($kt | get $ji) == $st {
            $kp = ($kp | update $ji $sp)
          } else {
            $kt = ($kt | insert $ji $st)
            $kp = ($kp | insert $ji $sp)
          }
          $added = ($added | append $st)
        }
      }
    }
    # audit: a retained interval introduced or re-recorded at this cut must
    # reproduce the unrestricted band over its whole clock range
    if $t_chg {
      $checks = $checks + 1
      let held = (owner_band $kt $kp $t)
      if $held != $b {
        $viol = $viol + 1
        if $first.kind == "none" { $first = { kind: "event", cut: $p, time: $t, want: $b, got: $held } }
      }
    }
    for s in $added {
      let si = (lb $kt $s)
      let sb = (band ($kp | get $si))
      let fb = (band ($fp | get (lb $ft $s)))
      let nk = (at $kt ($si + 1) null)
      let inside = (if $nk == null {
        ($chg | length) - (lb $chg ($s + 1))
      } else {
        (lb $chg $nk) - (lb $chg ($s + 1))
      })
      $checks = $checks + 1
      if $sb != $fb or $inside > 0 {
        $viol = $viol + 1
        if $first.kind == "none" {
          $first = { kind: "interval", cut: $p, time: $s, want: $fb, got: $sb, inside: $inside }
        }
      }
    }
  }
  # final-state cross-check: at the full cut both band functions must agree for
  # every recorded clock, independently of the incremental interval argument
  mut fv = 0
  mut i = 0
  mut j = -1
  while $i < ($ft | length) {
    if ($j + 1) < ($kt | length) and ($kt | get ($j + 1)) <= ($ft | get $i) {
      $j = $j + 1
    }
    if $j < 0 or (band ($kp | get $j)) != (band ($fp | get $i)) { $fv = $fv + 1 }
    $i = $i + 1
  }
  $viol = $viol + $fv
  $checks = $checks + ($ft | length)
  { marks: $out, violations: $viol, final: $fv, checks: $checks, first: $first, cuts: $n }
}

# Unrestricted winning band at (cut, bound), straight from the definition.
export def winner_band [times: list<int>, cut: int, bound: int] {
  mut best_t = -1
  mut best_p = -1
  mut p = 0
  while $p < $cut {
    $p = $p + 1
    let t = ($times | get ($p - 1))
    if $t <= $bound and ($t > $best_t or ($t == $best_t and $p > $best_p)) {
      $best_t = $t
      $best_p = $p
    }
  }
  if $best_p < 0 { -1 } else { band $best_p }
}

# Winning band of the retained subset with later records replacing earlier ones.
export def retained_band [ms: list, cut: int, bound: int] {
  retained_band_except $ms $cut $bound -1
}

export def retained_band_except [ms: list, cut: int, bound: int, skip: int] {
  mut best_t = -1
  mut best_p = -1
  mut i = 0
  for m in $ms {
    if $i != $skip and $m.introduced_at <= $cut and $m.time <= $bound and ($m.time > $best_t or ($m.time == $best_t and $m.position > $best_p)) {
      $best_t = $m.time
      $best_p = $m.position
    }
    $i = $i + 1
  }
  if $best_p < 0 { -1 } else { band $best_p }
}

# Exhaustive retained-vs-visible audit over every cut and every distinct-clock
# cell. Both band functions are swept once per cut.
export def audit_kept [times: list<int>, ms: list] {
  let n = ($times | length)
  let cs = (cells $times)
  let frows = (1..$n | each {|p| { t: ($times | get ($p - 1)), p: $p } } | sort-by t p)
  let m = ($frows | length)
  mut wrong = 0
  mut first = { kind: "none" }
  mut cut = 0
  while $cut <= $n {
    let krows = ($ms
      | where introduced_at <= $cut
      | sort-by time introduced_at
      | reverse
      | uniq-by time
      | reverse)
    mut fi = 0
    mut ki = 0
    mut bestp = -1
    mut kbestp = -1
    for bound in $cs {
      while $fi < $m and ($frows | get $fi).t <= $bound {
        let r = ($frows | get $fi)
        if $r.p <= $cut { $bestp = $r.p }
        $fi = $fi + 1
      }
      let kn = ($krows | length)
      while $ki < $kn and ($krows | get $ki).time <= $bound {
        $kbestp = ($krows | get $ki).position
        $ki = $ki + 1
      }
      let want = (if $bestp < 0 { -1 } else { band $bestp })
      let got = (if $kbestp < 0 { -1 } else { band $kbestp })
      if $want != $got {
        $wrong = $wrong + 1
        if $first.kind == "none" {
          $first = { kind: "kept", cut: $cut, time: $bound, want: $want, got: $got }
        }
      }
    }
    $cut = $cut + 1
  }
  { wrong: $wrong, first: $first }
}

# Same audit for the naive variant that marks only new positions.
export def audit_naive [times: list<int>, ms: list] {
  let n = ($times | length)
  let cs = (cells $times)
  let frows = (1..$n | each {|p| { t: ($times | get ($p - 1)), p: $p } } | sort-by t p)
  let m = ($frows | length)
  # a position stays naive-active while its last retained record is itself
  mut last = []
  for k in $ms {
    let i = (lb ($last | each {|x| $x.p }) $k.position)
    let ps = ($last | each {|x| $x.p })
    if $i < ($ps | length) and ($ps | get $i) == $k.position {
      $last = ($last | update $i { p: $k.position, n: $k.introduced_at })
    } else {
      $last = ($last | insert $i { p: $k.position, n: $k.introduced_at })
    }
  }
  let npos = ($last
    | where {|x| $x.n == $x.p }
    | each {|x| { t: ($times | get ($x.p - 1)), p: $x.p } }
    | sort-by t p)

  mut wrong = 0
  mut first = { kind: "none" }
  mut cut = 0
  while $cut <= $n {
    mut fi = 0
    mut ni = 0
    mut bestp = -1
    mut nbestp = -1
    for bound in $cs {
      while $fi < $m and ($frows | get $fi).t <= $bound {
        let r = ($frows | get $fi)
        if $r.p <= $cut { $bestp = $r.p }
        $fi = $fi + 1
      }
      while $ni < ($npos | length) and ($npos | get $ni).t <= $bound {
        let pn = ($npos | get $ni).p
        if $pn <= $cut { $nbestp = $pn }
        $ni = $ni + 1
      }
      let want = (if $bestp < 0 { -1 } else { band $bestp })
      let got = (if $nbestp < 0 { -1 } else { band $nbestp })
      if $want != $got {
        $wrong = $wrong + 1
        if $first.kind == "none" {
          $first = { kind: "naive", cut: $cut, time: $bound, want: $want, got: $got, full: $bestp, naive: $nbestp }
        }
      }
    }
    $cut = $cut + 1
  }
  { wrong: $wrong, first: $first }
}

# Every retained mark must carry a band that no other retained clock can supply
# at some cut: removing it breaks the visible band there.
export def necessary [times: list<int>, ms: list] {
  mut n = ($times | length)
  mut ok = 0
  mut bad = []
  mut j = 0
  for m in $ms {
    mut needed = false
    mut cut = $m.introduced_at
    while $cut <= $n and not $needed {
      if (retained_band_except $ms $cut $m.time $j) != (winner_band $times $cut $m.time) {
        $needed = true
      }
      $cut = $cut + 1
    }
    if $needed { $ok = $ok + 1 } else { $bad = ($bad | append $j) }
    $j = $j + 1
  }
  { needed: $ok, redundant: $bad }
}

# Exhaustive minimum-cardinality check of `marks` on tiny two-band histories:
# no strictly smaller retained subset reproduces every visible band, including
# ties and repeated clocks.
export def selftest [] {
  let vectors = [
    [5 3 8 1 9 2 7 4 6 0]
    [0 0 1 1 2 2 3 3 4 4]
    [9 8 7 6 5 4 3 2 1 0]
    [3 3 9 1 1 7 0 2 2 8]
  ]
  mut smaller_correct = 0
  mut masks = 0
  mut histories = 0
  for v in $vectors {
    let n = ($v | length)
    let k = ((marks $v).marks | length)
    let cs = (cells $v)
    mut code = 0
    while $code < (2 ** $n) {
      mut bits = 0
      mut b = 0
      while $b < $n {
        $bits = $bits + (($code bit-shr $b) mod 2)
        $b = $b + 1
      }
      if $bits < $k {
        $masks = $masks + 1
        mut sub = []
        mut q = 0
        while $q < $n {
          if (($code bit-shr $q) mod 2) == 1 {
            $sub = ($sub | append { introduced_at: ($q + 1), position: ($q + 1), time: ($v | get $q) })
          }
          $q = $q + 1
        }
        mut ok = true
        mut cut = 0
        while $cut <= $n and $ok {
          for bnd in $cs {
            if (retained_band $sub $cut $bnd) != (winner_band $v $cut $bnd) {
              $ok = false
              break
            }
          }
          $cut = $cut + 1
        }
        if $ok { $smaller_correct = $smaller_correct + 1 }
      }
      $code = $code + 1
    }
    $histories = $histories + 1
  }
  { histories: $histories, masks: $masks, smaller_correct: $smaller_correct }
}
