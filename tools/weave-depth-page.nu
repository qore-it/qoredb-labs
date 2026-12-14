# Verify page packing and the midpoint-balanced predecessor search.

export const PAGE: int = 4096
export const BAND: int = 9

export def entry_sizes [layout: string, lens: list<int>, kcounts: list<int>] {
  mut out = []
  mut i = 0
  while $i < ($lens | length) {
    let n = ($lens | get $i)
    let k = ($kcounts | get $i)
    let s = (match $layout {
      "Ticks" => (4 * $n)
      "Marks" => (2 * ($n // $BAND) + 4 * $k)
      "Order" => (8 * $n)
      "Pruned" => (8 * $k)
      _ => (error make {msg: $"unknown layout ($layout)"})
    })
    $out = ($out | append $s)
    $i = $i + 1
  }
  $out
}

export def ceil_page [n: int] { ($n + $PAGE - 1) // $PAGE }

# Pack whole entries in key then branch order: a start moves to the next page
# boundary only when the entry would not fit after the current tail.
export def pack [sizes: list<int>] {
  mut tail = 0
  for s in $sizes {
    if ($tail mod $PAGE) + $s > $PAGE {
      $tail = (($tail + $PAGE - 1) // $PAGE) * $PAGE
    }
    $tail = $tail + $s
  }
  { pages: (ceil_page $tail), bytes: $tail, key_bytes: ($sizes | math sum) }
}

# Index of the last entry holding the maximum.
export def widest [sizes: list<int>] {
  mut best = -1
  mut bi = 0
  mut i = 0
  for x in $sizes {
    if $best < 0 or $x >= $best {
      $best = $x
      $bi = $i
    }
    $i = $i + 1
  }
  { index: $bi, value: $best }
}

# Sorted (clock, recorded position) rows of one entry: every position for Order,
# only the retained ones for Pruned.
export def rows [layout: string, times: list<int>, marked: list<int>] {
  let n = ($times | length)
  let out = (if $layout == "Order" {
    1..$n | each {|p| { t: ($times | get ($p - 1)), p: $p } }
  } else {
    $marked | each {|p| { t: ($times | get ($p - 1)), p: $p } }
  })
  $out | sort-by t p
}

# Rightmost eligible recorded position, walking a midpoint-balanced tree and
# skipping any subtree whose minimum recorded position exceeds the cut.
export def seek_rows [ts: list, ps: list, cut: int, bound: int] {
  mut st = [{ s: 0, e: ($ts | length), i: 0, stage: 0 }]
  mut visits = 0
  mut pages = []
  mut res = -1
  while ($st | length) > 0 {
    let top = (($st | length) - 1)
    let fr = ($st | get $top)
    if $fr.stage == 0 and $fr.s >= $fr.e {
      $st = ($st | take $top)
      $res = -1
    } else {
      let i = ($fr.s + (($fr.e - $fr.s) // 2))
      if $fr.stage == 0 {
        $visits = $visits + 1
        let pg = (($i * 8) // $PAGE)
        if not ($pg in $pages) { $pages = ($pages | append $pg) }
        let mn = ($ps | skip $fr.s | take ($fr.e - $fr.s) | math min)
        if $mn > $cut {
          $st = ($st | take $top)
          $res = -1
        } else if ($ts | get $i) <= $bound {
          $st = ($st | update $top { s: $fr.s, e: $fr.e, i: $i, stage: 1 })
          $st = ($st | append { s: ($i + 1), e: $fr.e, i: 0, stage: 0 })
        } else {
          $st = ($st | update $top { s: $fr.s, e: $fr.e, i: $i, stage: 2 })
          $st = ($st | append { s: $fr.s, e: $i, i: 0, stage: 0 })
        }
      } else if $fr.stage == 1 {
        if $res >= 0 {
          $st = ($st | take $top)
        } else if ($ps | get $i) <= $cut {
          $st = ($st | take $top)
          $res = ($ps | get $i)
        } else {
          $st = ($st | update $top { s: $fr.s, e: $fr.e, i: $i, stage: 2 })
          $st = ($st | append { s: $fr.s, e: $i, i: 0, stage: 0 })
        }
      } else {
        $st = ($st | take $top)
      }
    }
  }
  { nodes: $visits, bytes: (8 * $visits), pages: ($pages | length), hit: $res }
}

# Sorted columns of the same tree for repeated probes.
export def axes [rws: list] {
  { ts: ($rws | each {|r| $r.t }), ps: ($rws | each {|r| $r.p }) }
}
