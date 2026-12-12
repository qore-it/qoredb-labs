# Rebuild layout incidence, work and queues from the frozen locality inputs.
use std assert

def cover [id: int] {
    # Each character denotes a consecutive two-key interval.
    let wide = [
        ["0123"] ["0" "123"] ["01" "23"] ["0" "1" "23"]
        ["012" "3"] ["0" "12" "3"] ["01" "2" "3"] ["0" "1" "2" "3"]
    ]
    let groups = [
        (if $id mod 2 == 0 { ["01"] } else { ["0" "1"] })
        (if ($id // 2) mod 2 == 0 { ["12"] } else { ["1" "2"] })
        (if ($id // 4) mod 2 == 0 { ["23"] } else { ["2" "3"] })
        ($wide | get ($id // 8))
    ]
    let tiles = ($groups | flatten | uniq)
    let touches = (["0" "1" "2" "3"] | each {|key|
        $tiles | where {|tile| $tile | str contains $key} | length
    })
    {
        base: ($tiles | length)
        probes: ($groups | each {|group| $group | length})
        edge: [$touches.0 $touches.3]
        overlap: [$touches.1 $touches.2]
        outside: [0 0]
    }
}

def replay [cfg: record, layout: record, arm: string] {
    let local = $arm != "forward"
    let index = $arm == "index"
    let affected = $cfg.profile != "outside"
    let counts = if $index { $layout | get $cfg.profile } else if $local and $affected { [1 1] } else { [0 0] }
    let base = if $index { $layout.base } else if $local { 32 } else { 0 }
    let fork = if $index { $counts.1 } else if $local and $affected { 8 } else { 0 }
    let install = $affected and ($index or ($local and $cfg.anchored))
    let transfer = if not $install { 0 } else if $index { 1 } else { 8 }
    mut service = []
    mut probes = 0
    mut maintenance = 0
    for g in 0..3 {
        let updates = if $index and $affected { 1 + ($counts | get ($g mod 2)) } else { 0 }
        let sync = if $install { $cfg.b } else { 0 }
        let extra = $updates + $sync + $transfer
        $maintenance += $extra
        $service = ($service | append (20 + $extra))
        for offset in 0..<$cfg.r {
            let w = if $cfg.mix == "wide" { 3 } else { ($g * $cfg.r + $offset) mod 4 }
            let lookups = if $index { $layout.probes | get $w } else { 1 }
            $probes += $lookups
            $service = ($service | append (if $local {19 + $lookups} else {24}))
        }
    }
    let window = {
        base_units:$base, fork_units:$fork, changes:($counts | append $counts),
        probes:$probes, delta_units:(4 * $transfer), installs:(if $install {4} else {0}),
        maintenance:$maintenance, service:$service
    }
    let foreground = $cfg.h * ($service | math sum)
    let transfers = 2 * ($base + $fork)
    let total = $foreground + $transfers
    mut peak = 0
    mut wait = 0
    mut debt = 0
    for _ in 1..$cfg.h {
        for ticks in $service {
            if $debt > $wait { $wait = $debt }
            let response = $debt + $ticks
            if $response > $peak { $peak = $response }
            $debt = if $response > 24 { $response - 24 } else { 0 }
        }
    }
    let pass = $peak <= 32 and 10 * $total <= 9 * 24 * $cfg.h * ($service | length)
    [$window {foreground:$foreground, transfers:$transfers, total:$total, peak:$peak, wait:$wait, debt:$debt, pass:$pass}]
}

def check [cell: record, layouts: list] {
    let c = $cell.config
    assert ($c.profile in [edge overlap outside] and $c.mix in [wide rotate])
    assert ($c.r in [1 2 4 8] and $c.h in [1 16] and $c.b in [0 4] and $c.anchored in [true false])
    assert ($cell.forward == (replay $c {} forward))
    assert ($cell.colocate == (replay $c {} colocate))
    assert (($cell.layouts | length) == 64)
    let results = ($layouts | enumerate | each {|e|
        let arm = (replay $c $e.item index)
        let score = $arm.1
        assert (($cell.layouts | get $e.index) == [$score.total $score.peak $score.wait $score.debt])
        if $e.index == 0 { assert ($cell.summary == $arm) }
        if $e.index == 63 { assert ($cell.elementary == $arm) }
        if $e.index == $cell.best { assert ($cell.selected == $arm) }
        $score | insert id $e.index
    })
    assert ($cell.minimum == ($results | get total | math min))
    let best = ($results | where pass == true | sort-by total peak id | get -o 0)
    assert ($cell.best == $best.id? and (($cell.selected == null) == ($best == null)))
    $results | where pass == true | get id
}

def report [rows: list, layouts: list] {
    let cases = ($rows | each {|row|
        let ids = (check $row $layouts)
        let c = $row.config
        # Post-hoc sensitivity only: this rule knows the scenario labels.
        let rule = if $c.profile != "overlap" { 0 } else if $c.mix == "wide" { 7 } else { 16 }
        {
            profile:$c.profile, forward:$row.forward.1.pass, colocate:$row.colocate.1.pass,
            summary:$row.summary.1.pass, indexed:($row.best != null), ids:$ids,
            mismatch:(($rule in $ids) != ($row.best != null))
        }
    })
    let fixed = (0..63 | each {|id|
        {id:$id, passes:($cases | where {|c| $id in $c.ids} | length)}
    })
    let most = ($fixed | get passes | math max)
    {
        best_fixed:($fixed | where passes == $most)
        rule_disagreements:($cases | where mismatch | length)
        summary_or_colocate:($cases | where {|c| $c.summary or $c.colocate} | length)
        index_or_colocate:($cases | where {|c| $c.indexed or $c.colocate} | length)
        results:($cases | group-by profile | items {|name, group|
            {
                profile:$name, cases:($group | length)
                forward:($group | where forward | length)
                colocate:($group | where colocate | length)
                summary:($group | where summary | length)
                indexed:($group | where indexed | length)
            }
        })
    }
}

def main [log: path, output: path] {
    let note = (open docs/research/locality-005.json)
    assert ((open --raw docs/research/locality-protocol.md | hash sha256) == $note.change.plan_sha256)
    let text = (open --raw $log)
    assert (not ($text | str contains "test result: FAILED"))
    let suites = ($text | parse -r '(?ms)^running 7 tests\n(?<suite>.*?)^test result: (?<result>[^\n]+)' | where {|s|
        $s.suite | str contains "test screen::predicate_locality ... "
    })
    assert (($suites | length) == 1) "expected one complete locality suite"
    assert ($suites.0.result | str starts-with "ok. 7 passed; 0 failed; 0 ignored;")
    let lines = ($suites.0.suite | lines | where {|line| $line != ""})
    let controls = [
        a_cancelled_phantom_still_invalidates_overlapping_predicates
        a_late_correction_does_not_share_a_latest_or_sibling_guard
        incremental_covers_match_every_eight_key_membership
        missing_or_partial_batches_cannot_advance_coverage
        pointer_changes_and_scope_drift_refuse_but_exact_lost_ack_replays
        replacement_at_the_same_cut_needs_new_proofs_and_complete_state
    ]
    for control in $controls {
        assert ($"test controls::($control) ... ok" in $lines) $"missing control: ($control)"
    }
    let start = ($controls | length)
    assert (($lines | length) == $start + 192 + 1 and ($lines | last) == "ok") "incomplete or spliced suite"
    let cases = ($lines | skip $start | drop 1 | enumerate | each {|line|
        let parts = ($line.item | split row "locality-cell ")
        let prefix = if $line.index == 0 { "test screen::predicate_locality ... " } else { "" }
        assert (($parts | length) == 2 and $parts.0 == $prefix) "unexpected locality record"
        $parts.1
    } | sort)
    let rows = ($cases | each {from json})
    assert (($rows | length) == 192 and ($rows | get config | uniq | length) == 192)
    let layouts = (0..63 | each {|id| cover $id })
    let counts = (report $rows $layouts)
    let raw = ($cases | str join (char newline)) + (char newline)
    assert (($raw | hash sha256) == $note.evidence_sha256) "changed locality evidence"
    assert (not ($output | path exists)) "use a fresh destination"
    $raw | save $output
    print $counts.results
    print ($counts | reject results | to nuon)
}
