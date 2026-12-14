# Reuse equal clock sequences across labelled paths.

use weave-depth-space.nu *

export def chk [cond: bool, label: string, fails: list] {
  if $cond { $fails } else { $fails | append $label }
}

export def bump [tally: record, key: string, n: int] {
  $tally | upsert $key (($tally | get $key) + $n)
}

export def ilog2 [m: int] {
  mut h = 0
  mut v = $m
  while $v > 1 {
    $v = $v // 2
    $h = $h + 1
  }
  $h
}

def prefix_max [counts: list<int>] {
  mut out = [0]
  mut best = 0
  for c in $counts {
    if $c > $best { $best = $c }
    $out = ($out | append $best)
  }
  $out
}

def prefix_sum [vals: list<int>] {
  mut out = [0]
  mut s = 0
  for v in $vals {
    $s = $s + $v
    $out = ($out | append $s)
  }
  $out
}

export def shape_state [shape: string, depths:list<int>] {
  let vecs = (0..63 | each {|i| clocks $shape ($i // 4) ($i mod 4) 128 })
  let keys = ($vecs | each {|v| $v | to json -r })
  mut uniq = []
  mut firsts = []
  mut i = 0
  for k in $keys {
    if not ($k in $uniq) {
      $uniq = ($uniq | append $k)
      $firsts = ($firsts | append $i)
    }
    $i = $i + 1
  }
  mut dmap = []
  for k in $keys {
    mut j = 0
    mut hit = 0
    for u in $uniq {
      if $u == $k { $hit = $j }
      $j = $j + 1
    }
    $dmap = ($dmap | append $hit)
  }
  mut dmarks = []
  mut intr = []
  mut rest = []
  mut back = []
  mut peak = []
  mut viol = 0
  mut checks = 0
  mut first = { kind: "none" }
  mut d = 0
  for fi in $firsts {
    let times = ($vecs | get $fi)
    let res = (marks $times)
    $viol = $viol + $res.violations
    $checks = $checks + $res.checks
    if $res.first.kind != "none" and $first.kind == "none" { $first = $res.first }
    let ms = $res.marks
    $dmarks = ($dmarks | insert $d $ms)
    $intr = ($intr | insert $d ($ms | each {|m| $m.introduced_at }))
    $rest = ($rest | insert $d (prefix_sum ($ms | each {|m| if $m.position < $m.introduced_at { 1 } else { 0 } })))
    let br = ($fi mod 4)
    $back = ($back | insert $d (prefix_sum ($ms
      | each {|m|
        let a = (location $br $m.position).run
        let b = (location $br $m.introduced_at).run
        if $a != $b { 1 } else { 0 }
      })))
    # multiplicity of marks introduced at the same cut
    mut mult = []
    mut prev = -1
    mut run = 0
    for m in $ms {
      if $m.introduced_at == $prev { $run = $run + 1 } else { $run = 1 }
      $prev = $m.introduced_at
      $mult = ($mult | append $run)
    }
    $peak = ($peak | insert $d (prefix_max $mult))
    $d = $d + 1
  }
  # distinct-clock counts per distinct history and per depth
  mut dcount = []
  mut d2 = 0
  for fi in $firsts {
    let times = ($vecs | get $fi)
    let br = ($fi mod 4)
    mut row = []
    for r in $depths {
      let len = (path_len $br $r)
      $row = ($row | append (($times | take $len | uniq | length)))
    }
    $dcount = ($dcount | insert $d2 $row)
    $d2 = $d2 + 1
  }
  {
    shape: $shape
    vecs: $vecs
    dmap: $dmap
    firsts: $firsts
    dmarks: $dmarks
    intr: $intr
    rest: $rest
    back: $back
    peak: $peak
    dcount: $dcount
    violations: $viol
    audited: $checks
    first: $first
  }
}
