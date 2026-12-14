# Independent Select 024 fixture arithmetic: labels, effective times, bands,
# selection counts on both time axes, the blocked-witness check and the Gaps
# delete frontier. Derived from docs/research/select-protocol.md, not from data.

export const KEYS = 16
export const BANDS = 4
export const VIEWS = 9
export const BRANCHES = 3
export const CUT = 18
export const STARS = 64
export const SHAPES = ['Clock' 'Shuffle' 'Reverse' 'Corrections' 'Ties' 'Gaps']
export const LAYOUTS = ['Flat' 'Log' 'Switch' 'Formula']

export def label [shape: string, k: int] {
    if $shape == 'Gaps' or $shape == 'Shuffle' { $k * $k + 3 * $k + 7 } else { $k + 1 }
}

export def effective [shape: string, k: int, b: int, p: int] { if $shape == 'Clock' or $shape == 'Shuffle' { 3 * $p } else if $shape == 'Reverse' { 60 - 3 * $p } else if $shape == 'Ties' { 5 * (($p + 2 * $k + $b) mod 5) } else if $k == 0 and $p <= 9 { 30 + $p } else if $k == 0 and $p == 10 { 2 + $b } else { (17 * $p + 11 * $k + 7 * $b) mod 59 } }

export def ordinal [shape: string, layout: string, k: int, band: int] {
    let n = (if $layout == 'Log' { $band * $KEYS + $k } else { $k * $BANDS + $band })
    if $shape == 'Shuffle' { ($n * 37 + 19) mod $STARS } else { $n }
}

# 576 facts in feed order: band, slot, key.
export def fixture [shape: string] {
    0..($BANDS * $VIEWS * $KEYS - 1) | each {|i|
        let band = ($i // ($VIEWS * $KEYS))
        let slot = (($i // $KEYS) mod $VIEWS)
        let k = ($i mod $KEYS)
        let position = ($slot + 1 + (if $band == 0 { 0 } else { $VIEWS }))
        let b = (if $band == 0 { 0 } else { $band - 1 })
        {
            k: $k,
            band: $band,
            slot: $slot,
            position: $position,
            effective: (effective $shape $k $b $position),
            deleted: ($shape == 'Gaps' and $position >= 12 and $position <= 14),
            key: (label $shape $k)
        }
    }
}

# Effective axis selection for one (key, branch, cut, threshold), or null.
export def winner [facts: list, k: int, branch: int, cut: int, t: int] {
    $facts
    | where {|f| $f.k == $k and $f.position <= $cut and ($f.band == 0 or $f.band == $branch + 1) and $f.effective <= $t }
    | sort-by effective position
    | last
}

export def latest [facts: list, k: int, branch: int, cut: int] {
    $facts
    | where {|f| $f.k == $k and $f.position <= $cut and ($f.band == 0 or $f.band == $branch + 1) }
    | sort-by position
    | last
}

# Exact counts over the whole finite surface: 16 keys, 3 branches, 19 cuts,
# 66 effective thresholds, and 21 recorded choices (0..18, Oldest, Latest).
export def counts [shape: string] {
    let facts = (fixture $shape)
    mut live = 0
    mut empty = 0
    mut deleted = 0
    mut rlive = 0
    mut rdel = 0
    mut rempty = 0
    mut diff = 0
    for k in 0..($KEYS - 1) {
        let kf = ($facts | where {|f| $f.k == $k })
        for branch in 0..($BRANCHES - 1) {
            for cut in 0..$CUT {
                let vis = ($kf | where {|f| $f.position <= $cut and ($f.band == 0 or $f.band == $branch + 1) })
                let n = ($vis | length)
                if $n == 0 {
                    $empty += 66
                    $rempty += 21
                } else {
                    let eff = ($vis | sort-by effective position)
                    let emin = ($eff | get 0 | get effective)
                    $empty += ([($emin + 1) 66] | math min)
                    let ei = ($eff | enumerate | each {|e|
                        let cur = $e.item
                        let nxt = (if ($e.index + 1) < $n { ($eff | get ($e.index + 1)).effective } else { 65 })
                        let lo = ([$cur.effective (-1)] | math max)
                        let hi = ([($nxt - 1) 64] | math min)
                        {lo: $lo, hi: $hi, id: $"($cur.band):($cur.position)", del: $cur.deleted}
                    } | where {|x| $x.hi >= $x.lo })
                    for x in $ei {
                        if $x.del { $deleted += ($x.hi - $x.lo + 1) } else { $live += ($x.hi - $x.lo + 1) }
                    }
                    let posn = ($vis | sort-by position)
                    let m = ($posn | length)
                    $rempty += 1
                    let ri = ($posn | enumerate | each {|e|
                        let cur = $e.item
                        let nxt = (if ($e.index + 1) < $m { ($posn | get ($e.index + 1)).position } else { 19 })
                        let lo = ([$cur.position 0] | math max)
                        let hi = ([($nxt - 1) 18] | math min)
                        {lo: $lo, hi: $hi, id: $"($cur.band):($cur.position)", del: $cur.deleted}
                    })
                    for x in $ri {
                        if $x.del { $rdel += ($x.hi - $x.lo + 1) } else { $rlive += ($x.hi - $x.lo + 1) }
                    }
                    let first = ($posn | get 0)
                    let last = ($posn | get ($m - 1))
                    if $first.deleted { $rdel += 1 } else { $rlive += 1 }
                    if $last.deleted { $rdel += 1 } else { $rlive += 1 }
                    let ehi = ($emin - 1)
                    let phi = (($posn | get 0 | get position) - 1)
                    let sind = {lo: (-1), hi: $ehi, id: ''}
                    let ei2 = ([$sind] | append $ei)
                    let srec = {lo: 0, hi: $phi, id: ''}
                    let ri2 = ([$srec] | append $ri)
                    mut ai = 0
                    mut bi = 0
                    for t in 0..$CUT {
                        while ($ai + 1) < ($ei2 | length) and ($ei2 | get ($ai + 1) | get lo) <= $t { $ai += 1 }
                        while ($bi + 1) < ($ri2 | length) and ($ri2 | get ($bi + 1) | get lo) <= $t { $bi += 1 }
                        if ($ei2 | get $ai | get id) != ($ri2 | get $bi | get id) { $diff += 1 }
                    }
                }
            }
        }
    }
    {
        effective: ($KEYS * $BRANCHES * ($CUT + 1) * 66),
        recorded: ($KEYS * $BRANCHES * ($CUT + 1) * 21),
        live: $live,
        empty: $empty,
        deleted: $deleted,
        rec_live: $rlive,
        rec_del: $rdel,
        rec_empty: $rempty,
        different_axes: $diff
    }
}

# The blocked Formula witnesses: a naive key-major band choice must disagree
# with the band that actually holds the winner, and the ordinal must be the
# Formula ordinal of that band.
export def witness [shape: string, w: record] {
    let facts = (fixture $shape)
    let k = (0..($KEYS - 1) | where {|x| (label $shape $x) == $w.key } | get 0)
    let band = (if $w.t >= 30 { $w.branch + 1 } else { 0 })
    let predicted = ($k * $BANDS + $band)
    let actual = (winner $facts $k $w.branch $w.cut $w.t)
    let aband = (if $actual == null { -1 } else { $actual.band })
    {
        shape: $shape,
        key_index: $k,
        found: ($actual != null),
        predicted: $predicted,
        predicted_matches: ($predicted == $w.predicted),
        actual_band: $aband,
        actual_position: (if $actual == null { -1 } else { $actual.position }),
        required: (if $actual == null { -1 } else { ordinal $shape 'Formula' $k $aband }),
        required_matches: ($actual != null and (ordinal $shape 'Formula' $k $aband) == $w.required),
        disagrees: ($predicted != $w.required)
    }
}

# Gaps keeps the branch-scoped delete at recorded positions 12..14 and the
# restore at 15; the latest visible position stays Deleted through the gap.
export def gaps-frontier [] {
    let facts = (fixture 'Gaps')
    let cuts = (0..($CUT + 1) | each {|cut|
        {
            cut: $cut,
            states: (0..($KEYS - 1) | each {|k|
                let l = (latest $facts $k 1 $cut)
                if $l == null { 'none' } else if $l.deleted { 'deleted' } else { 'live' }
            } | uniq)
        }
    })
    let state = {|cut| ($cuts | where {|c| $c.cut == $cut } | get 0 | get states)}
    let cut11 = (do $state 11)
    let cut12 = (do $state 12)
    let cut13 = (do $state 13)
    let cut14 = (do $state 14)
    let cut15 = (do $state 15)
    {
        cut11: $cut11,
        cut12: $cut12,
        cut13: $cut13,
        cut14: $cut14,
        cut15: $cut15,
        ok: ($cut11 == ['live'] and $cut12 == ['deleted'] and $cut13 == ['deleted'] and $cut14 == ['deleted'] and $cut15 == ['live'])
    }
}

# The dense-regular premise Formula is admitted on: canonical labels, identity
# ordinals, clock effective times and no deletions. Return the violating count.
export def regular-violations [shape: string] {
    let facts = (fixture $shape)
    let bad = ($facts | where {|f| ($f.key != $f.k + 1) or ((ordinal $shape 'Formula' $f.k $f.band) != (4 * $f.k + $f.band)) or ($f.effective != 3 * $f.position) or $f.deleted })
    let label = ($facts | where {|f| $f.key != $f.k + 1 } | length)
    let ords = ($facts | where {|f| (ordinal $shape 'Formula' $f.k $f.band) != (4 * $f.k + $f.band) } | length)
    let clock = ($facts | where {|f| $f.effective != 3 * $f.position } | length)
    let gone = ($facts | where {|f| $f.deleted } | length)
    {label: $label, ordinal: $ords, clock: $clock, deleted: $gone, total: ($bad | length)}
}
