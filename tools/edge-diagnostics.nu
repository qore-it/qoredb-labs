use std assert
use edge-prices.nu [shift-stats star-list frame calendars bill price check case-limit charge edge-query]

def ceil-div [a:int b:int] {($a + $b - 1) // $b}
def align [a:int b:int] {(ceil-div $a $b) * $b}
def pop [m:int] {$m | format bits | str replace -ar '[^1]' '' | str length}
def stage [dir:path name:string] {open --raw ($dir | path join $"($name).out") | from json}

def pack [r:record canopy:bool] {
    let s = $r.pack
    assert ($s.unit in [1 512 4096] and $s.tickets == 0 and $s.metadata_bytes == 512)
    let divisor = if $s.isolated {80} else {1}
    let copies = if $r.layout == 'Image' or $r.detach {9} else {1}
    let width = if $canopy {4516 + 32 * $r.canopy.depth} else {$r.placement | split row '-' | last | into int}
    let main = align $width $s.unit
    let extra = align 4160 $s.unit
    let records = align (25 * $copies) $divisor
    let side = if not $canopy and $r.standalone_catalog { $divisor } else {0}
    let allocated = $main * $records + $extra * $side
    let previous = if $canopy {ceil-div 64 $r.canopy.capacity} else {0}
    let memory = if $canopy {6250000} else {3125000}
    let expected = {unit:$s.unit isolated:$s.isolated data_width:$main locator_width:$extra
        data_records:$records locator_records:$side allocated:$allocated
        units:((ceil-div ($allocated * 4096) 4160) + 576 + $previous)
        tickets:0 metadata_bytes:512 locator_accesses:8 max_accesses:1
        memory_bps:$memory read_increment:((edge-query $main) - 457812500)}
    assert ($s == $expected and $r.temporary_bytes == 2 * ($allocated + 576))
    let versions = 10000000000 * $r.pb
    let stars = ceil-div $versions 9
    if $canopy {
        let h = $r.canopy
        assert ($r.layout == Log and not $r.detach and $r.scenario == Raw and not $s.isolated)
        assert ($s.unit in [512 4096] and $h.capacity == (1 | bits shl $h.depth))
        assert ($h.bytes == $width and $h.width == $main and $h.slot_slack == $main - $width)
        assert ($h.stars == $stars and $h.roots == (ceil-div $stars $h.capacity) and $h.root_bytes == $h.roots * 64)
        assert ($h.staging_per_copy == $h.capacity * 900000 and $h.unsealed_bytes == $h.capacity * $main * 25)
        assert ($h.fill.bulk == [9 5 1])
        for f in $h.fill {
            assert ($f.run_seconds == (ceil-div (9 * $h.capacity) (100 * $f.bulk)))
            assert ($f.slow_seconds == (ceil-div (90 * $h.capacity) $f.bulk))
            assert ($f.day == ($f.run_seconds <= 86400) and $f.slow_day == ($f.slow_seconds <= 86400))
        }
        let required = if $r.all_limit != null {64 * (ceil-div ($stars * (1000000 - $r.all_limit)) (1000000 * $h.capacity))}
        assert ($h.minimum_hot == $required)
    } else {
        assert ($r.resident_bytes == 576 * $stars)
        let bytes = if $r.all_limit != null {64 * (ceil-div ($versions * (1000000 - $r.all_limit)) 1000000)}
        assert ($r.minimum_hot_bytes == $bytes)
    }
    $copies
}

def row [r:record cals:list old:list canopy:bool] {
    let copies = pack $r $canopy
    let raw = if $r.scenario == Raw {1000000} else {625000}
    let star = ($old | where {|s|$s.layout == $r.layout and $s.detach == $r.detach and $s.raw == $raw} | get 0.star)
    let div = if $r.churn {1} else {9}
    let credit = if $r.replace {$copies * ($raw // 10)} else {0}
    let before = if $r.replace {1} else {0}
    let all = [9 5 1] | each {|m|
        let prior = frame $star $raw $m
        let b = ($prior.bodies | get $before) + (ceil-div ($m * ($r.pack.units - $credit)) 9)
        let adj = {body:$b bulk:$m verification:(ceil-div (100 * $m * 900576) $div)
            temporary_write_per_owner:(ceil-div ($r.temporary_bytes * 50 * $m) $div)}
        {frame:$prior adj:$adj}
    }
    assert ($all.adj == $r.groups and ($r.limits | length) == 48)
    mut masks = [0 0 0 0 0 0 0]
    mut bound = 1000000
    for i in 0..47 {
        let f = $all | get ($i // 16)
        let oracle = check (bill ($cals | get $i) $r.slow $f.adj.body) $f.frame $r.pb $r.slow true
        let x = {oracle:$oracle memory:$r.pack.memory_bps verification:$f.adj.verification
            temporary:$f.adj.temporary_write_per_owner pb:$r.pb}
        let cap = case-limit $x $r.pack
        assert ($cap == ($r.limits | get $i)) $"wrong cold threshold ($i)"
        if $cap == null {$bound = -1} else {
            if $cap < $bound {$bound = $cap}
            for e in ([0 100000 250000 500000 1000000 1000000] | enumerate) {
                if $cap >= $e.item {
                    let bit = if $e.index == 5 {6} else {$e.index}
                    $masks = $masks | update $bit {|m|$m | bits or (1 | bits shl $i)}
                }
            }
            if (price $x (charge $r.pack 1000000 true false)).fits {
                $masks = $masks | update 5 {|m|$m | bits or (1 | bits shl $i)}
            }
        }
        if $i == 47 {
            assert ((price $x $r.pack.read_increment) == $r.case190_hit)
            assert ((price $x (charge $r.pack 1000000 false false)) == $r.case190_miss)
        }
    }
    assert ($masks == $r.masks and ($masks | each {|m|pop $m}) == $r.pass)
    assert ($r.all_limit == (if $bound >= 0 {$bound}))
    {hits:$r.pass.0 cold:$r.pass.4}
}

def diagnose [data:path name:string cals:record old:list canopy:bool] {
    let report = stage $data $name
    let rows = $report.rows
    let n = if $canopy {1088} else {7680}
    assert (($rows | length) == $n and not $report.qualification_evidence)
    let checks = $rows | par-each --threads 16 {|r|
        row $r ($cals | get ($r.pb | into string)) $old $canopy
    }
    assert (($checks | length) == $n)
    let tallies = {rows:$n boundaries:($n * 48) all_hits:($checks | where hits == 48 | length)
        all_cold:($checks | where cold == 48 | length)}
    if $canopy {
        let frontiers = $rows | group-by pb slow replace churn pack.unit --to-table | each {|g|
            let q = $g.items
            let max_d = if $g.pb == 2 {32} else {34}
            assert ($q.canopy.depth == (0..$max_d | each {|d|$d}))
            let fits = $q | where pass.0 == 48
            let deepest = {|v|$v | each {|x|$x.canopy.depth} | append [-1] | math max}
            {pb:$g.pb slow:$g.slow unit:$q.0.pack.unit replace:$g.replace churn:$g.churn
                deepest:(do $deepest $fits) in_day:(do $deepest ($fits | where canopy.fill.2.day == true))
                thin_day:(do $deepest ($fits | where canopy.fill.2.slow_day == true))}
        } | sort-by pb slow unit replace churn
        assert (($frontiers | length) == 32)
        let focused = $rows | where pb == 2 and slow == 25 and replace and not churn and pack.unit == 512 |
            where {|r|$r.canopy.depth in [0 2 3 6 9 18 19 32]} | each {|r|
                $r.canopy | reject fill | merge {steady:$r.canopy.fill.2 cap:$r.all_limit pass:$r.pass
                    pool_slack:(8000000000 - $r.case190_hit.read - $r.case190_hit.write)}
            }
        $tallies | merge {frontiers:$frontiers focus:$focused}
    } else {
        let focused = $rows | where pb == 2 and layout == Log and not detach and scenario == Raw and replace and not pack.isolated and placement == One-4608 |
            each {|r|{unit:$r.pack.unit slow:$r.slow churn:$r.churn catalog:$r.standalone_catalog
                cap:$r.all_limit pass:$r.pass hot:$r.minimum_hot_bytes hit:$r.case190_hit miss:$r.case190_miss}}
        $tallies | merge {focus:$focused}
    }
}

export def diagnostics [data:path] {
    let mix = open ($data | path join mix.json)
    let cals = {"2":(calendars $mix 2) "10":(calendars $mix 10)}
    let old = star-list (shift-stats 1024)
    {direct:(diagnose $data direct-price $cals $old false) canopy:(diagnose $data canopy-price $cals $old true)}
}
