use std assert
use edge-prices.nu [bill frame check price edge-query shift-stats]
use select-prices-model.nu [adjust ilog2 canopy-pack popcount]
use select-prices-grid.nu [prior-star grids-of bulks-of]

def ceildiv [a:int b:int] {($a + $b - 1) // $b}
def stage [dir:path name:string] {open --raw ($dir | path join $"($name).out") | from json}
def instance [r:record] {$"($r.shape)-($r.runs)-($r.layout)"}
def group [r:record] {[$r.pb $r.slow $r.replace $r.churn $r.allocation $r.online] | to nuon}

def geometry [r:record g:record pack:record] {
    let n = $r.runs
    let groups = ceildiv ($r.pb * 10000000000) (576 * $n)
    let prior = $r.online and $n > 1
    let meta = 288 * $n + 1024 + 32 * $g.pages
    let old = if $prior {288 * ($n - 1) + 1024 + 32 * $g.old_pages} else {0}
    let pages = $g.pages + 5 * $n + (if $prior {$g.old_pages} else {0})
    let bytes = $pages * $pack.locator_width
    let retained = $meta + $old + (ceildiv ($bytes * 4096) 4160)
    let resident = ($meta + $old + 64 * $n + $g.key_bytes + (if $prior {$g.old_bytes} else {0})) * $groups
    let levels = (ilog2 ($groups - 1)) + 2
    let lookup = 16 * $levels + 528 + $g.work
    let line = if $r.layout in [Order Pruned] {$lookup + 7 * $g.work} else {$lookup}
    let refresh = ceildiv ($n * $groups * 128) 2592000
    let prefix = $r.online and not $r.churn
    let seals = if $prefix {$n} else {1}
    let runs = if $prefix {$n * ($n + 1) // 2} else {$n}
    let indexes = if $prefix {$g.prefix_pages} else {$g.pages}
    let written = 288 * $runs + 1024 * $seals + 32 * $indexes + (5 * $runs + $indexes) * $pack.locator_width
    let amortize = if $r.churn {1} else {576 * $n}
    let charge = (edge-query $pack.locator_width) * $g.cold
    {retained:$retained resident:$resident refresh:$refresh written:$written replay:(20480 * $runs)
        amortize:$amortize lookup:$lookup memory:(ceildiv ($lookup * 200000000) 4096)
        line:(ceildiv ($line * 200000000) 4096) cold:$charge}
}

def calculate [v:record calendar:record star:record p:record d:record] {
    let prior = frame $star 1000000 $calendar.bulk
    let owner = adjust $p $v.replace $v.churn $calendar.bulk $prior.bodies
    let part = ceildiv ($d.retained * $calendar.bulk) (576 * $v.runs)
    let allocation = bill $calendar.calendar $v.slow ($owner.body + $part)
    let control = check $allocation $prior $v.pb $v.slow true
    let rate = $calendar.bulk * 100
    let hot = $rate * 32
    let repair = ceildiv $hot 7
    let half = ceildiv $repair 2
    let audit = ceildiv $hot 30
    let metadata = ceildiv ($d.written * $rate) $d.amortize
    let build = ceildiv ($d.replay * $rate) $d.amortize
    let ingress = $control.ingress + $repair
    let link = $control.link.0 + $half
    let ok = $control.fits and $link <= $v.pb * 800000000 and $ingress <= $v.pb * 1800000000
    let oracle = $control | merge {
        fits:$ok stored:($control.stored + $hot * 345600)
        read:($control.read + 4 * ($hot + $audit) + $repair + $build + $d.refresh)
        write:($control.write + 2 * ($hot + $metadata + $d.refresh) + $repair)
        source:($control.source + 2 * $hot + $half + $audit + $build + $d.refresh)
        target:($control.target + $hot + $repair + $metadata + $d.refresh)
        link:[$link $control.link.1] ingress:$ingress restore:($control.restore + $repair)
    }
    let cell = {oracle:$oracle memory:($p.memory_bps + $d.memory)
        verification:$owner.verification temporary:$owner.temporary_write_per_owner pb:$v.pb}
    let base = price $cell $p.read_increment
    let room = $v.pb * 4000000000 - $base.read - $base.write
    let source = $v.pb * 1280000000 - $base.source
    let limit = if $base.fits {
        let service = 6 * ($source + (ceildiv $p.read_increment 6)) - $p.read_increment
        let spare = [$room $service] | math min
        [1000000 ($spare * 1000000 // $d.cold)] | math min
    }
    let extra = $d.line - $d.memory
    let masks = [$base.fits ($limit != null and $limit >= 10000) ($limit == 1000000)
        (price $cell ($p.read_increment + $d.cold + (edge-query $p.locator_width))).fits
        (price $cell ($p.read_increment + (edge-query $p.data_width))).fits
        ($base.fits and $source >= $extra and $room >= $extra)]
    let receipt = {adjusted:($owner | update body ($owner.body + $part)) oracle:$oracle memory:$cell.memory pb:$v.pb}
    {limit:$limit masks:$masks hit:$base miss:(price $cell ($p.read_increment + $d.cold)) receipt:$receipt}
}

export def baseline [data:path] {
    let mix = open ($data | path join mix.json)
    let grids = grids-of $mix (bulks-of $mix)
    let star = prior-star (shift-stats 1024)
    let rows = (stage $data compact-price).rows | where shape == Corrections and layout == Ticks and width == 4 and whole_entry
    let bills = $rows | par-each --threads 6 --keep-order {|r|
        let p = canopy-pack $r.allocation
        let d = $r.directory
        let spec = {retained:(576 + (ceildiv (6 * $p.locator_width * 4096) 4160))
            memory:$d.query_memory line:$d.query_memory cold:(edge-query $p.locator_width)
            refresh:$d.policy_refresh written:(576 + 6 * $p.locator_width) replay:20480
            amortize:(if $r.churn {1} else {576})}
        let calendar = $grids | get ($r.pb | into string)
        let inputs = $r | insert runs 1
        let claims = $calendar | each {|c|calculate $inputs $c $star $p $spec}
        assert ($r.ceilings == $claims.limit and $r.case190 == $claims.47.hit)
        $r | select pb slow churn replace allocation all_limit | merge {lookup:$d.lookup
            shared:($r.pb * 4000000000 - $claims.47.hit.read - $claims.47.hit.write)}
    }
    assert (($bills | length) == 32)
    let binding = $bills | where pb == 2 and slow == 25 and replace and not churn and allocation == 512 | get 0
    assert ($binding.shared == 274100 and $binding.lookup == 1120 and $binding.all_limit == 540)
    {deployments:($bills | length) limits:(48 * ($bills | length)) binding:$binding}
}

def verify [g:record grids:record star:record shapes:record] {
    let list = $g.items
    let column = $list.0
    let price_key = group $column
    let pb = $column.pb
    let p = canopy-pack $column.allocation
    let grid = $grids | get ($pb | into string)
    assert ($pb in [2 10] and $column.slow in [25 100] and $p.unit in [512 4096])
    assert ([$column.online $column.churn $column.replace] | all {|v|$v in [true false]})
    assert (($list | each {|r|instance $r} | uniq | length) == 128)
    let samples = $list | each {|r|
        let shape = $shapes | get (instance $r)
        let cost = geometry $r $shape $p
        let d = $r.directory
        assert ($d.lookup == $cost.lookup and $d.resident == $cost.resident) $"resident (instance $r) ($price_key)"
        assert ($d.work == $shape.work and $d.cold == $shape.cold and $d.cold_extra == $cost.retained)
        assert ($d.query_memory == $cost.memory and $d.line_memory == $cost.line and $d.policy_refresh == $cost.refresh)
        assert ($d.build_bytes == $cost.written and $d.replay_bytes == $cost.replay)
        assert ($d.resident_gb == ([8 32 128 512 2048] | each {|gb|$cost.resident <= $gb * 1000000000}))
        assert ($r.measured == ($shape | select witness builder index_sha256 pointers_sha256))
        {row:$r price:$cost}
    }
    let computed = $samples | group-by {|s|
        $s.price | reject resident | insert runs $s.row.runs | to nuon
    } --to-table | each {|b|
        let first = $b.items.0
        let cases = $grid | each {|c|calculate $first.row $c $star $p $first.price}
        let caps = $cases.limit
        let digest = $cases.receipt | to json -r | hash sha256
        let lim = if null not-in $caps {$caps | math min}
        let masks = 0..5 | each {|j|
            $cases | enumerate | where {|c|$c.item.masks | get $j} |
                reduce --fold 0 {|c,m|$m + (1 | bits shl $c.index)}
        }
        let counts = $masks | each {|m|popcount $m}
        for pair in $b.items {
            let r = $pair.row
            assert ($r.case190 == $cases.47.hit) $"case 190 ($price_key) (instance $r): ($r.case190 | to nuon) vs ($cases.47.hit | to nuon)"
            assert ($r.miss190 == $cases.47.miss and $r.billing_sha256 == $digest) $"recomputed bills ($price_key) (instance $r)"
            assert ($r.ceilings == $caps and $r.all_limit == $lim) $"ppm ($price_key) (instance $r)"
            assert ($r.masks == $masks and $r.pass == $counts) $"masks ($price_key) (instance $r)"
        }
        $b.items | length
    }
    {rows:($computed | math sum) prices:($computed | length)}
}

export def sample [d:path rows:list] {
    let mix = open ($d | path join mix.json)
    let catalog = (stage $d depth).rows | each {|r|{name:(instance $r) data:$r}} | transpose -ird
    verify {key:sample items:$rows} (grids-of $mix (bulks-of $mix)) (prior-star (shift-stats 1024)) $catalog
}

export def costs [data:path] {
    let mix = open ($data | path join mix.json)
    let models = grids-of $mix (bulks-of $mix)
    let star = prior-star (shift-stats 1024)
    let shapes = (stage $data depth).rows | each {|r|{name:(instance $r) data:$r}} | transpose -ird
    let all = stage $data price
    assert ($all.schema == 'qoredb-weave/price/v1' and not $all.qualification_evidence)
    assert ($all.depth_sha256 == (open --raw ($data | path join depth.out) | hash sha256))
    let groups = $all.rows | group-by {|r|group $r} --to-table
    assert (($groups | length) == 64 and ($all.rows | length) == 8192)
    let checked = $groups | par-each --threads 12 {|g|verify $g $models $star $shapes}
    assert (($checked.rows | math sum) == 8192)
    let small = $all.rows | where pb == 2 and slow == 25 and allocation == 512 and replace and not churn |
        each {|r|
            {runs:$r.runs history:$r.shape layout:$r.layout online:$r.online
                memory:$r.directory.resident lookup:$r.directory.lookup room:(8000000000 - $r.case190.read - $r.case190.write)
                ppm:$r.all_limit resident:$r.pass.0 percent:$r.pass.1 cold:$r.pass.2 both:$r.pass.3 extra:$r.pass.4 line:$r.pass.5}
        }
    {ok:true prior:(baseline $data) rows:($checked.rows | math sum) distinct:($checked.prices | math sum)
        limits:(8192 * 48) focus:$small}
}
