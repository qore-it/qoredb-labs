use std assert
use edge-prices.nu [shift-stats price charge edge-query]
use select-prices-grid.nu [bulks-of grids-of prior-star]
use select-prices-model.nu [SHAPES POINTS MEMORY ONE canopy-pack ilog2 popcount quote limit-of case-view probe]

def stage [d:path name:string] {open --raw ($d | path join $"($name).out") | from json}
def ceildiv [n:int d:int] {($n + $d - 1) // $d}
def label [r:record] {$"($r.shape)-($r.layout)-($r.width)"}

def encoded [d:path r:record plans:list log:record] {
    let f = $r.files
    let w = $r.width
    let steps = $r.layout == Steps
    let groups = $plans | group-by key --to-table | sort-by -n key
    let n = $plans | each {|p|$p.report.segments | length} | math max
    let sizes = $groups | each {|g|
        let m = $g.items | each {|p|$p.report.segments | length} | math sum
        if $steps {20 + $m + $w * ($m - 3)} else {16 + 36 * $w}
    }
    let branch = if $steps {20 + $n + $w * ($n - 1)} else {16 + 18 * $w}
    assert ($r.branch_bytes == $branch and $r.whole_bytes == ($sizes | math max))
    assert ($f.sizes == $sizes and $f.longest == (if $steps {$n} else {18}))
    mut left = 4096
    mut pages = [0]
    for size in $sizes {
        if $left < $size {$pages = $pages | append 0; $left = 4096}
        $left -= $size
        $pages = $pages | update (($pages | length) - 1) {|v|$v + 1}
    }
    assert ($f.occupancy == $pages and $f.key_bytes == ($sizes | math sum))
    assert ($f.index == 4096 * ($pages | length) and $f.auxiliary_pages == 5 + ($pages | length))
    assert ($f.replay == 20480 and $f.anchor == 384 + 32 * $f.auxiliary_pages and $f.records == 8192000)
    assert ($f.bodies == $log.files.bodies and $f.body_pages == 1600)
    let dir = $d | path join compact (label $r)
    for name in [anchor.bin records.bin feed.bin index.bin] {
        let h = open --raw ($dir | path join $name) | hash sha256
        assert ($h == ($f.manifest | get $name))
        if $name in [records.bin feed.bin] {assert (($h == ($log.files.manifest | get $name)) == ($w == 1))}
    }
    let q = $r.results
    let population = $groups | each {|g|
        let events = $g.items | each {|p|
            let ts = $p.plan.early | append $p.plan.late | uniq
            let count = if $w == 1 {
                $ts | each {|v|[$v ($v - 1) ($v + 1)]} | flatten | uniq | length
            } else {3 * ($ts | length)}
            {bounds:($ts | length) points:(19 * ($count + 2))}
        }
        {bounds:($events.bounds | math sum) n:($events.points | math sum) bytes:(($events.points | math sum) * ($sizes | get ($g.key | into int)))}
    }
    assert ($q.probes == ($population.n | math sum) and $q.events == ($population.bounds | math sum))
    assert ($q.extremes == 96 and $q.probes == 19 * ($q.extremes + $q.gaps + $q.events))
    assert ($q.hot == {auxiliary:0 data:$q.probes feed:0 resident:($population.bytes | math sum)})
    assert ($q.cold == {auxiliary:$q.probes data:$q.probes feed:0 resident:0})
    assert ($q.live + $q.deleted + $q.absent == $q.probes and ($q.deleted > 0) == ($r.shape == Gaps))
    {key:(label $r) value:{pages:$f.auxiliary_pages sizes:($sizes | sort) branch:$branch whole:($sizes | math max)}}
}

def capacity [sorted:list runs:int resident:int budget:int] {
    if $budget < $resident {return null}
    mut free = $budget - $resident
    mut hits = 0
    for n in $sorted {
        let admitted = [$runs ($free // $n)] | math min
        $hits += $admitted
        $free -= $admitted * $n
    }
    ceildiv ((16 * $runs - $hits) * $ONE) (16 * $runs)
}

def minimum [sorted:list runs:int resident:int ppm:any] {
    if $ppm == null {return null}
    mut needed = ceildiv (16 * $runs * ($ONE - $ppm)) $ONE
    mut bytes = $resident
    for n in $sorted {
        let keep = [$runs $needed] | math min
        $needed -= $keep
        $bytes += $keep * $n
    }
    $bytes
}

def mask [limits:list rate:any] {
    if $rate == null {return 0}
    $limits | enumerate | where {|v|$v.item != null and $v.item >= $rate} |
        reduce --fold 0 {|v,b| $b + (1 | bits shl $v.index)}
}

def caching [r:record f:record] {
    let runs = ceildiv ($r.pb * 10000000000) 576
    let seal = 448 + 32 * $f.pages
    let resident = $seal * $runs
    let route = $f.sizes | math sum
    let total = $resident + $runs * $route
    let length = if $r.whole_entry {$f.whole} else {$f.branch}
    let lookup = 16 * ((ilog2 ($runs - 1)) + 2) + 528 + $length
    let misses = $MEMORY | each --keep-empty {|gb|capacity $f.sizes $runs $resident ($gb * 1000000000)}
    let worst = $MEMORY | each --keep-empty {|gb|
        let budget = $gb * 1000000000
        if $budget >= $total {0} else if $budget >= $resident {$ONE}
    }
    let aux = $f.pages * (canopy-pack $r.allocation).locator_width
    let directory = {runs:$runs seal_bytes:$seal route_bytes:$route aux_bytes:$aux full_resident:$total
        fence_resident:$resident lookup:$lookup query_memory:(ceildiv (200000000 * $lookup) 4096)
        policy_refresh:(ceildiv (128 * $runs) 2592000) miss_ppm:$misses adversarial:$worst}
    assert ($directory == $r.directory) $"directory (label $r)"
    assert ($r.minimum == (minimum $f.sizes $runs $resident $r.all_limit))
    assert ($r.cache == ($misses | each {|m|mask $r.ceilings $m}))
    assert ($r.adversarial == ($worst | each {|m|mask $r.ceilings $m}))
    assert ($r.under_cap == ($r.cache | each {|m|popcount $m}))
}

def prices [group:list grid:list star:record] {
    let r = $group.0
    let p = canopy-pack $r.allocation
    let bills = $grid | each {|input|quote $input $r.directory $p $star $r.pb $r.slow $r.replace $r.churn}
    let hash = $bills | to json -r | hash sha256
    let caps = $bills | each --keep-empty {|c|limit-of $c $p}
    let all = if null not-in $caps {$caps | math min}
    let fixed = $POINTS | each {|m|mask $caps $m}
    let aux = edge-query $p.locator_width
    let extra = [$aux (2 * $aux) (edge-query $p.data_width) $aux] | each {|cost|
        $bills | enumerate | where {|c|probe $c.item $p $cost} |
            reduce --fold 0 {|c,b|$b + (1 | bits shl $c.index)}
    }
    let start = price (case-view $bills.47) $p.read_increment
    let end = price (case-view $bills.47) (charge $p $ONE false false)
    for row in $group {
        assert ($row.billing_sha256 == $hash) $"unreproduced compact bill (label $row)"
        assert ($row.case190 == $start and $row.miss190 == $end and $row.ceilings == $caps and $row.all_limit == $all)
        assert ($row.extra == $extra and $row.fixed == $fixed and $row.stress == ($extra | each {|m|popcount $m}))
        assert ($row.pass == ($fixed | each {|m|popcount $m}))
    }
    $hash
}

export def compact-study [d:path] {
    let study = stage $d compact
    let original = (stage $d physical).rows | where layout == Log
    let switches = (stage $d switches).rows | group-by shape
    let costs = stage $d compact-price
    assert (($study.rows | length) == 48 and ($costs.rows | length) == 3072)
    let keys = $study.rows | par-each --threads 6 --keep-order {|r|
        assert ($r.width in [1 2 4 8] and $r.layout in [Ticks Steps] and $r.shape in $SHAPES)
        encoded $d $r ($switches | get $r.shape) ($original | where shape == $r.shape | get 0)
    } | transpose -ird
    assert (($keys | columns | length) == 48)
    for pair in ($study.rows | chunks 2) {
        assert ($pair.0.shape == $pair.1.shape and $pair.0.width == $pair.1.width)
        assert (($pair.0.results | reject hot) == ($pair.1.results | reject hot))
        for name in [feed.bin records.bin] {assert (($pair.0.files.manifest | get $name) == ($pair.1.files.manifest | get $name))}
    }
    let ids = $costs.rows | par-each --threads 8 {|r|
        assert ($r.pb in [2 10] and $r.slow in [25 100] and $r.allocation in [512 4096])
        assert ($r.replace in [true false] and $r.churn in [true false] and $r.whole_entry in [true false])
        caching $r ($keys | get (label $r))
        [(label $r) $r.pb $r.slow $r.replace $r.churn $r.allocation $r.whole_entry] | to nuon
    }
    assert (($ids | uniq | length) == 3072)
    let star = prior-star (shift-stats 1024)
    let mix = open ($d | path join mix.json)
    let grids = grids-of $mix (bulks-of $mix)
    let totals = $costs.rows | group-by {|r|
        [$r.pb $r.slow $r.replace $r.churn $r.allocation $r.directory.seal_bytes $r.directory.query_memory] | to nuon
    } --to-table | par-each --threads 8 {|g|
        prices $g.items ($grids | get ($g.items.0.pb | into string)) $star
    }
    let focus = $costs.rows | where pb == 2 and slow == 25 and allocation == 512 and replace and not churn |
        where shape in [Corrections Clock Ties] | each {|r|
            {shape:$r.shape codec:$r.layout width:$r.width entire:$r.whole_entry
                lookup:$r.directory.lookup resident:$r.directory.full_resident min:$r.minimum ppm:$r.all_limit
                room:(8000000000 - $r.case190.read - $r.case190.write) fit:$r.pass.0 cold:$r.stress.0
                gb32:$r.under_cap.1 gb128:$r.under_cap.2}
        }
    {ok:true deployments:($ids | length) distinct_bills:($totals | length)
        trials:($study.rows | length) queries:($study.rows.results.probes | math sum) focus:$focus}
}
