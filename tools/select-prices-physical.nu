#!/usr/bin/env nu
# Independent rebuild of the Select 024 temporal directories from the shape
# rules.  Only sizes, page packing and the descriptor anchor are needed by the
# price grid; the feed bytes are not reproduced.
use select-prices-model.nu [cd nm]

export const KEYS = 16
export const BANDS = 4
export const VIEWS = 9
export const PAGE = 4096
export const REPLAY = 20_480
export const I64_MIN = -9223372036854775808

export def key-label [shape: string, key: int] {
    if $shape in ["Gaps" "Shuffle"] { ($key * $key + 3 * $key + 7) } else { ($key + 1) }
}
export def effective-time [shape: string, key: int, band: int, position: int] {
    match $shape {
        "Clock" | "Shuffle" => (3 * $position)
        "Reverse" => (60 - 3 * $position)
        "Ties" => (5 * (($position + 2 * $key + $band) mod 5))
        _ => (if $key == 0 and $position <= 9 { 30 + $position } else if $key == 0 and $position == 10 { 2 + $band } else { ((17 * $position + 11 * $key + 7 * $band) mod 59) })
    }
}
export def ordinal-of [shape: string, layout: string, key: int, band: int] {
    let n = if $layout == "Log" { ($band * $KEYS + $key) } else { ($key * $BANDS + $band) }
    if $shape == "Shuffle" { (($n * 37 + 19) mod ($KEYS * $BANDS)) } else { $n }
}
# Legal through-prefix interval per event boundary (select_space::intervals).
export def cells-of [early: list, late: list] {
    let events = (($early ++ $late ++ [$I64_MIN]) | sort | uniq)
    $events | each {|from|
        let eligible = ($early | where {|v| $v <= $from })
        let best = if ($eligible | is-empty) { null } else { $eligible | sort | last }
        let candidates = ($late | enumerate | where {|e|
            ($e.item <= $from) and (($best == null) or ($e.item >= $best)) })
        let hi = if ($candidates | is-empty) { ($late | length) } else { ($candidates | first | get index) }
        {from: $from, lo: (if $best == null { 0 } else { $hi }), hi: $hi}
    }
}
# Longest-prefix greedy partition (select_space::partition).
export def segments-of [early: list, late: list] {
    let cells = (cells-of $early $late)
    let n = ($cells | length)
    mut segments = []
    mut start = 0
    while $start < $n {
        mut max_lo = $start
        mut min_hi = $start
        mut end = ($start + 1)
        while $end < $n {
            let c = ($cells | get $end)
            if ($c.lo > ($cells | get $min_hi).hi) or ($c.hi < ($cells | get $max_lo).lo) { break }
            if $c.lo > ($cells | get $max_lo).lo { $max_lo = $end }
            if $c.hi < ($cells | get $min_hi).hi { $min_hi = $end }
            $end = ($end + 1)
        }
        $segments = ($segments | append {from: ($cells | get $start).from, through: ($cells | get $max_lo).lo})
        $start = $end
    }
    $segments
}
export def stamps [shape: string, key: int, band: int] {
    let b = (if $band > 0 { $band - 1 } else { 0 })
    let base = (if $band > 0 { 10 } else { 1 })
    0..8 | each {|slot| effective-time $shape $key $b ($base + $slot) }
}
export def switches [shape: string, key: int, branch: int] {
    segments-of (stamps $shape $key 0) (stamps $shape $key ($branch + 1))
}
# Per-branch switch counts decide both key entry size and the longest entry.
export def entry-shape [shape: string, layout: string] {
    if $layout == "Flat" {
        return {sizes: (0..15 | each { 1760 }), longest: 36}
    }
    if $layout == "Formula" {
        return {sizes: [], longest: 0}
    }
    let counts = (0..15 | each {|key| 0..2 | each {|branch| (switches $shape $key $branch) | length } })
    {sizes: ($counts | each {|c| 32 + 16 * ($c | math sum) }), longest: ($counts | flatten | math max)}
}
# Whole key entries in key order without crossing a 4 KiB page.
export def pack-files [shape: string, layout: string] {
    let entry = (entry-shape $shape $layout)
    mut size = 0
    mut occupancy = []
    for width in $entry.sizes {
        if (($size mod $PAGE) + $width) > $PAGE { $size = ((cd $size $PAGE) * $PAGE) }
        if ($size mod $PAGE) == 0 { $occupancy = ($occupancy | append 0) }
        let last = (($occupancy | length) - 1)
        $occupancy = ($occupancy | update $last {|v| $v + 1 })
        $size = ($size + $width)
    }
    let index = if ($entry.sizes | is-empty) { 0 } else { ((cd $size $PAGE) * $PAGE) }
    let aux = (cd ($REPLAY + $index) $PAGE)
    let pointers = if ($entry.sizes | is-empty) { 0 } else { 16 * $KEYS }
    {
        anchor: (128 + $pointers + 32 * $aux)
        index: $index, replay: $REPLAY, auxiliary_pages: $aux
        longest: $entry.longest, sizes: $entry.sizes, occupancy: $occupancy
    }
}
# Formula needs every key on the exact Clock rule before it may be admitted.
export def regular-clock [] {
    mut witness = []
    for band in 0..3 {
        for key in 0..15 {
            let position = (if $band == 0 { 1 } else { 10 })
            let want = (4 * $key + $band)
            let got = (ordinal-of "Clock" "Formula" $key $band)
            let time = (effective-time "Clock" $key (if $band > 0 { $band - 1 } else { 0 }) $position)
            if $got != $want or $time != (3 * $position) or (key-label "Clock" $key) != ($key + 1) {
                $witness = ($witness | append {band: $band, key: $key})
            }
        }
    }
    $witness
}
