use std assert

const ARMS = [Control Pack Tail Both]
const RATES = [200000 125000 80000 60000 50000 40000 30000 20000]

export def name [c:record] {
    let prefix = if $c.arm? == null {''} else {$"($c.arm)-"}
    $"($prefix)g($c.groups)-w($c.warm)-p($c.period_us)-r($c.repeat)"
}

def sequence [] {
    let orders = [$RATES ($RATES | reverse) [60000 50000 80000 40000 125000 30000 200000 20000]]
    mut result = []
    for order in ($orders | enumerate) {
        for price in $order.item {
            let first = (($RATES | enumerate | where item == $price | get 0.index) + $order.index) mod 2
            for depth in [($first * 32) (32 - 32 * $first)] {
                $result = $result | append {warm:$depth period_us:$price groups:32 repeat:$order.index}
            }
        }
    }
    $result
}

def selected [counts:list target:int] {
    let rates = $RATES | zip $counts | where {|p|$p.1 >= $target}
    if not ($rates | is-empty) {$rates | last | get 0}
}

def crossing [rows:list depth:int criterion:string] {
    let field = match $criterion {reserve => 'reserved' deadline => 'deadline_fit' busy => 'busy_fit'}
    let counts = $RATES | each {|p|
        $rows | where {|x|$x.case.warm == $depth and $x.case.period_us == $p and $x.case.groups == 32 and ($x.bill | get $field)} | length
    }
    let prefix = $counts | take while {|x|$x == 3} | length
    let contiguous = if $prefix > 0 {$RATES | get ($prefix - 1)}
    {warm:$depth criterion:$criterion passes:$counts contiguous_us:$contiguous
        fastest_all_us:(selected $counts 3) fastest_single_us:(selected $counts 1)}
}

export def staircase [native:record crossed:record] {
    let limits = [0 32] | each {|depth|[deadline reserve busy] | each {|f|crossing $native.rows $depth $f}} | flatten
    assert ($limits == $native.crossings and $crossed.crossings == [])
    let reserved = $limits | where criterion == reserve | each {|r|$r.passes | take while {|n|$n == 3} | length} | math min
    let i = [6 ([0 ($reserved - 1)] | math max)] | math min
    let long = [$i ($i + 1)] | each {|j|{warm:0 period_us:($RATES | get $j) groups:96 repeat:0}}
    let cases = sequence
    assert ($native.rows.case == ($cases ++ $long))
    let short = $cases | where period_us in [200000 80000 60000 50000]
    let test = $short | append {warm:0 period_us:125000 groups:96 repeat:0}
    let matched = $test | enumerate | each {|c|
        0..3 | each {|i|$c.item | insert arm ($ARMS | get (($i + $c.index) mod 4))}
    } | flatten
    assert ($crossed.rows.case == $matched)
    $limits
}

export def resources [native:record pin:string] {
    let usage = $native.rows | each {|r|
        let n = $r.case.groups
        {frames:(($r.frames * 1000000 + $r.retained - 1) // $r.retained)
            fg:(($r.bill.foreground + $n - 1) // $n) voter:((($r.bill.voter | math max) + $n - 1) // $n)}
    }
    {schema:'qoredb-capacity/resources/v1' qualification_evidence:false source_sha256:$pin
        frame_low_ppm:($usage.frames | math min) frame_high_ppm:($usage.frames | math max)
        fg_min_ns:($usage.fg | math min) fg_max_ns:($usage.fg | math max)
        voter_min_ns:($usage.voter | math min) voter_max_ns:($usage.voter | math max)
        bytes_per_group:7552 positions:4}
}

def fixed [records:list] {
    $ARMS | each {|arm|
        let rows = $records | where case.arm == $arm
        let peak = $rows.bill | each {|b|[$b.foreground $b.copy $b.audit] | math max} | math sum
        {arm:$arm cases:($rows | length) fits:($rows.bill | where reserved | length)
            timely:($rows.bill.timely | math sum) peak_sum:$peak}
    }
}

def choose [records:list] {
    let scores = fixed $records
    let most = $scores | where fits == ($scores.fits | math max)
    $most | where timely == ($most.timely | math max) | sort-by peak_sum arm | get 0.arm
}

def oracle [rows:list] {
    let groups = $rows | chunks 4
    let costs = $groups | each {|group|
        assert (($group | length) == 4 and ($group.case.arm | uniq | length) == 4)
        let successes = $group | where bill.reserved | get case.arm | sort
        {rate:$group.0.case.period_us warm:$group.0.case.warm repeat:$group.0.case.repeat
            choices:$successes timely:($group.bill.timely | math max)}
    }
    {cases:($costs | length) fits:($costs | where {|c|not ($c.choices | is-empty)} | length)
        timely:($costs.timely | math sum) observed:$costs}
}

export def alternatives [cross:record] {
    let short = $cross.rows | where case.groups == 32
    let held = $short | where case.repeat == 2
    let train = $short | where case.repeat < 2
    let comparison = [200000 80000 60000 50000] | each {|p|
        let cells = $short | where case.period_us == $p
        let selected = choose ($train | where case.period_us == $p)
        let validation = $held | where case.period_us == $p and case.arm == $selected
        let scores = fixed $cells
        let free = oracle $cells
        assert (($validation | length) == 2 and $free.cases == 6)
        {period_us:$p fixed:$scores joint:($scores | where fits == 6 | get arm)
            free:$free.fits oracle_joint:($free.fits == 6) rule:$selected held:($validation | where bill.reserved | length)
            held_timely:($validation.bill.timely | math sum)}
    }
    let best = choose $train
    let free = oracle $short
    let outcomes = fixed $short
    {fixed:$outcomes free:$free rates:$comparison residual:($free.fits - ($outcomes.fits | math max))
        held:{fixed:(fixed $held) selected_fixed:$best rate_fits:($comparison.held | math sum)
            rate_timely:($comparison.held_timely | math sum) oracle:(oracle $held)}
        long:(fixed ($cross.rows | where case.groups == 96))}
}
