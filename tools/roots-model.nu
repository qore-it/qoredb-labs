#!/usr/bin/env nu
use std assert

def masks [n] {
    mut sizes = [0]
    for _ in 0..<$n {$sizes = ($sizes ++ ($sizes | each {|x| $x + 1}))}
    $sizes | enumerate | each {|x| {mask:$x.index n:$x.item}}
}

def profile [name width] {
    let all = (masks (if $name == Selector {1} else {9}))
    let loss = ($all | where {|r|
        match $name {
            "Selector" => ($r.n == 0)
            "Ordered" => ($r.n <= 4)
            "Zones" => ([7 56 448] | any {|x| ($r.mask bit-and $x) == $r.mask})
            _ => ($r.n <= 1)
        }
    })
    let step = if $name in [Ordered Zones] {8} else {$width}
    let levels = (0..9 | each {|n|
        match $name {
            "Selector" => (if $n == 0 {0} else {$width})
            "Grants" => ([([0 (8 * ($n - 4))] | math max) $width] | math min)
            _ => (if $n < 5 {0} else {$step})
        }
    })
    let spans = ($loss | each {|m|
        $all | where {|x| ($m.mask bit-and $x.mask) == 0} | each {|v|
            let lo = ($levels | get $v.n)
            let hi = ($levels | get ($v.n + $m.n))
            let base = $width - $step
            let lower = $base + $lo
            let upper = $base + $hi
            {missing:$m.mask positive:$v.mask lower:$lower upper:$upper debt:($hi - $lo)}
        }
    } | flatten)
    let worst = ($spans | get debt | math max)
    let fit = (0..$width | where {|indexed|
        $spans | all {|s| $s.upper - ([$s.lower $indexed] | math min) <= 8}
    })
    let prior = if ($fit | is-empty) {null} else {$fit.0}
    {
        name:$name width:$width waves:($width // $step) observations:($spans | length)
        example:($spans | where debt == $worst | get 0)
        worst:$worst minimum_installed:$prior fit:($worst <= 8)
        per_wave_us:(8 * $step) half_us:(4 * $step)
    }
}

def main [origin:path] {
    let prev = (open docs/research/origin-015.json)
    let sha = (open --raw $origin | hash sha256)
    assert ($prev.evidence_sha256 == $sha)
    let controls = (open $origin | get checked.layouts)
    assert (($controls|where name == nine|get 0.guaranteed) == 32)
    assert (($controls|where name == 'nine-zones'|get 0.guaranteed) == 8)
    let cells = ([8 32] | each {|n|
        [Ordered Grants Zones Selector Wide] | each {|p| profile $p $n}
    } | flatten)
    for c in $cells {
        if $c.name == Wide and $c.width == 32 {
            assert (not $c.fit and $c.minimum_installed == null)
        } else {
            assert ($c.fit and $c.minimum_installed == $c.width - 8)
        }
    }
    print ({origin:$sha cells:$cells} | to json -r)
}
