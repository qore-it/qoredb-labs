# Independently replay the published policies and bound the minimum by information cell.
use std assert

const PROFILES = [declared predictable ambiguous changing spaced burst mixed private]
const RULES = [Serial Server Batch Left Right ClientCue Cue Persist Toggle]

def observations [profile: string] {
    let residuals = (0..31 | each {|i|
        match $profile {
            declared => 0
            predictable => (1 - ($i mod 2))
            ambiguous | private => ([0 1 1 0] | get ($i mod 4))
            changing => (($i // 8) mod 2)
            spaced => (if $i in [7 15 23 31] { 1 } else { 0 })
            burst => (if $i in 12..15 { 1 } else { 0 })
            mixed => ([0 0 0 0 0 1 1 0] | get ($i mod 8))
        }
    })
    $residuals | enumerate | each {|item|
        let h = ($item.index // 4) mod 2
        let p = if $item.index == 0 { 0 } else { $residuals | get ($item.index - 1) }
        {
            cell: (2 * $h + $p)
            actual: ([L R] | get (($h + $item.item) mod 2))
        }
    }
}

def bound [row: record, offers: list] {
    let distance = if $row.placement == "remote" { 4 } else { 0 }
    let penalties = ($offers | group-by cell | values | each {|group|
        let n = $group | length
        let left = $group | where actual == L | length
        let errors = [$left ($n - $left)] | math min
        let forward = $n * $distance
        let guess = $errors * ($distance + $row.price)
        let batch = if $row.width == 2 { $row.price * $n } else { $forward }
        if $row.profile == "private" { $forward } else { [$forward $guess $batch] | math min }
    })
    640 + ($penalties | math sum)
}

def replay [row: record, offers: list, score: record, overhead: int] {
    let map = match $score.name {
        Serial | Server => "----"
        Batch => (if $row.width == 2 { "****" } else { "----" })
        Left => "LLLL"
        Right => "RRRR"
        Cue | ClientCue => "LLRR"
        Persist => "LRRL"
        Toggle => "RLLR"
        Oracle => "----"
        _ => $score.name
    }
    assert ($map =~ '^[-LR*]{4}$')
    assert ($row.width == 2 or not ($map | str contains '*'))
    let keys = ($map | split chars)
    let fallback = if $score.name in [Serial ClientCue] { 4 } else if $row.placement == "near" { 2 } else { 3 }
    mut wait = 0
    mut peak = 0
    mut peak_wait = 0
    mut hops = 0
    mut extra = 0
    mut misses = 0
    mut streak = 0
    mut longest = 0
    for offer in $offers {
        let read = if $row.profile == "private" {
            "-"
        } else if $row.profile == "declared" or $score.name == "Oracle" {
            $offer.actual
        } else {
            $keys | get $offer.cell
        }
        let miss = $read in [L R] and $read != $offer.actual
        let depth = if $miss or $read == "-" { $fallback } else { 2 }
        let pair = if $miss or $read == "*" { 1 } else { 0 }
        if $miss {
            $misses += 1
            $streak += 1
        } else {
            $streak = 0
        }
        $longest = ([$longest $streak] | math max)
        $extra += $pair
        $hops += $depth
        let latency = $wait + 12 + 4 * $depth + $pair * $row.price + $overhead
        $peak_wait = ([$wait $peak_wait] | math max)
        $peak = ([$peak $latency] | math max)
        $wait = ([0 ($latency - 24)] | math max)
    }
    let total = 32 * (12 + $overhead) + 4 * $hops + $extra * $row.price
    assert ($score.acked == 32 and $score.hops == $hops and $score.work == $total)
    assert ($score.bytes == 8192 + 128 * $extra and $score.bytes <= 12288)
    assert ($score.misses == $misses and $score.longest == $longest)
    assert ($score.debt == $wait and $score.peak == $peak and $score.peak_wait == $peak_wait)
    assert ($score.pass == ($peak <= 32 and 10 * $total <= 6912))
}

def check-cell [row: record] {
    assert ($row.profile in $PROFILES and $row.placement in [near remote])
    assert ($row.width in [1 2] and $row.price in [1 4])
    let count = if $row.profile in [declared private] { 1 } else { ($row.width + 2) ** 4 }
    assert ($row.maps == $count)
    let offers = (observations $row.profile)
    assert ($row.minimum == (bound $row $offers))
    assert (($row.fixed | get name) == $RULES)
    for score in $row.fixed { replay $row $offers $score 0 }
    let passing = ($row.fixed | where pass == true | sort-by work peak)
    assert ($row.best == ($passing | get -o 0))
    assert ($row.oracle.name == "Oracle")
    replay $row $offers $row.oracle 0
    for choice in [[key charge]; [table 0] [charged 1]] {
        let score = ($row | get $choice.key)
        let min_cost = $row.minimum + 32 * $choice.charge
        if $score == null {
            assert (10 * $min_cost > 6912) "missing table not excluded by work bound"
        } else {
            assert ($score.name =~ '^[-LR*]{4}$' and $score.pass and $score.work == $min_cost)
            replay $row $offers $score $choice.charge
        }
    }
}

def main [log: path, output: path] {
    let note = (open docs/research/dependency-004.json)
    assert ((open --raw docs/research/dependency-protocol.md | hash sha256) == $note.change.plan_sha256)
    let text = (open --raw $log)
    assert (not ($text | str contains "test result: FAILED"))
    let suites = ($text | parse -r '(?ms)^running 7 tests\n(?<suite>.*?)^test result: ok\. 7 passed; 0 failed; 0 ignored;' | where {|s|
        $s.suite | str contains "test screen::dependent_read_screen ... "
    })
    assert (($suites | length) == 1) "expected one complete dependent-read suite"
    let lines = ($suites.0.suite | lines)
    for control in [
        a_lost_ack_is_resolved_from_one_complete_durable_outcome
        every_guess_rechecks_only_the_actual_predicate
        later_conflicts_and_coverage_gaps_never_publish
        no_speculation_or_prediction_history_crosses_a_private_boundary
        "protocol::a_misbinding_cannot_supply_an_empty_predicate"
        stale_owner_is_retried_at_the_same_cut_or_the_budget_refuses
    ] {
        assert ($"test ($control) ... ok" in $lines) $"missing control: ($control)"
    }
    let cases = ($lines | where {|l| $l | str contains "dependency-cell "} | each {|l|
        let parts = ($l | split row "dependency-cell ")
        assert (($parts | length) == 2)
        $parts.1
    } | sort)
    let rows = ($cases | each { from json })
    assert (($rows | length) == 64)
    assert (($rows | select profile placement width price | uniq | length) == 64)
    for row in $rows { check-cell $row }
    let raw = ($cases | str join (char newline)) + (char newline)
    assert (($raw | hash sha256) == $note.evidence_sha256) "changed dependency evidence"
    assert (not ($output | path exists)) "use a fresh destination"
    $raw | save $output
    for key in [table charged] {
        let winners = ($rows | where {|r|
            let candidate = ($r | get $key)
            $candidate != null and ($r.best == null or $candidate.work < $r.best.work)
        })
        let robust = ($winners | group-by {|r| $"($r.profile)/($r.placement)/($r.width)"} | items {|scope, pair|
            if ($pair | length) == 2 { $scope }
        } | where {|scope| $scope != null} | sort)
        print $"($key): ($winners | length)/64 improvements; both prices: ($robust | to nuon)"
    }
}
