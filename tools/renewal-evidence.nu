# Recompute Renewal 003 from the frozen schedule and emitted observations.
use std assert

def check-view [view: record] {
    let old = {Live: [[2 0] 2]}
    let late = {Live: [[3 0] 6]}
    let erased = {NotRetained: [2 1]}
    assert ($view.pinned == $old and $view.latest == $late)
    assert ($view.fork == {Deleted: {id: [4 0], predecessor: [2 0]}})
    assert ($view.as_of == [$late $old])
    assert ($view.prior == {Live: [[1 1] 4]} and $view.redaction == $erased)
    assert ($view.feed == [[2 [$old $erased {Live: [[2 2] 5]}]] [3 [$late {Live: [[3 1] 7]}]]])
}

def check-cost [row: record] {
    assert ($row.registered == 9 + 4 * $row.extra)
    assert ($row.root_writes == 19 + 8 * $row.extra)
    let copies = if $row.crash == 1 { 6 } else { 3 }
    let m = $row.movement
    assert ($m.copied_rows == $copies and $m.verified_rows == 15 + $copies)
    assert ($m.slot_updates == 3 and $m.retire_checks == 6)
    let g = $row.guards
    assert ($g.issued == 4 and $g.release_attempts == 8 and $g.released == 4)
    if $row.index == "Reverse" {
        assert ($g.index_probes == 12 and $g.index_writes == 8)
        assert ($g.frontier_writes == 0 and $g.peak_entries == 4)
    } else {
        # A release leaves a gap iff a smaller ticket completes later.
        let gaps = ($row.order | enumerate | where {|e|
            $row.order | skip ($e.index + 1) | any {|n| $n < $e.item}
        } | length)
        let peak = (1..3 | each {|i|
            let ended = ($row.order | slice 0..<$i)
            let next_open = ([1 2 3 4] | where {|n| $n not-in $ended} | math min)
            $ended | where {|n| $n > $next_open} | length
        } | math max)
        assert ($g.index_probes == 2 + 2 * $gaps)
        assert ($g.index_writes == 2 * $gaps)
        assert ($g.frontier_writes == 4 - $gaps and $g.peak_entries == $peak)
    }
}

def main [log: path, output: path] {
    let note = (open docs/research/renewal-003.json)
    let plan = (open --raw docs/research/renewal-protocol.md | hash sha256)
    assert ($plan == $note.change.plan_sha256) "renewal plan changed"
    let text = (open --raw $log)
    assert (not ($text | str contains "test result: FAILED"))
    let suites = ($text | parse -r '(?ms)^running 9 tests\n(?<suite>.*?)^test result: ok\. 9 passed; 0 failed; 0 ignored;' | where {|s|
        $s.suite | str contains "test interrupted_renewal ... "
    })
    assert (($suites | length) == 1) "expected one complete renewal suite"
    let lines = ($suites.0.suite | lines)
    for name in [
        a_self_consistent_but_foreign_extent_is_not_coverage
        a_snapshot_cannot_witness_its_own_erasure_freshness
        either_side_of_the_switch_fences_a_stale_acquisition
        highest_completion_or_a_replayed_decrement_can_release_a_live_reader
        incomplete_wrong_or_unsealed_replacement_cannot_publish
        missing_companion_never_produces_a_partial_feed
        retirement_rechecks_both_destinations_and_guard_evidence
        stalled_first_borrow_leaves_debt_for_completed_readers
    ] {
        assert ($"test controls::($name) ... ok" in $lines) $"missing control: ($name)"
    }
    let cases = ($lines | where {|l| $l | str contains "renewal-case "} | each {|l|
        let pair = ($l | split row "renewal-case ")
        assert (($pair | length) == 2)
        $pair.1
    } | sort)
    let rows = ($cases | each {from json})
    assert (($rows | length) == 576)
    assert (($rows | select index extra order early crash | uniq | length) == 576)
    for row in $rows {
        assert ($row.index in [Reverse Frontier] and $row.extra in [0 16 256])
        assert ($row.early in [true false] and $row.crash in 0..7)
        assert (($row.order | sort) == [1 2 3])
        check-view $row.observed
        check-cost $row
    }
    let raw = ($cases | str join (char newline)) + (char newline)
    assert (($raw | hash sha256) == $note.evidence_sha256) "renewal evidence changed"
    assert (not ($output | path exists)) "use a fresh output file"
    $raw | save $output
    $rows | group-by index | items {|index, cells|
        let writes = ($cells | get guards | each {|g| $g.issued + $g.index_writes + $g.frontier_writes})
        {index:$index, checked:($cells | length), min_writes:($writes | math min), max_writes:($writes | math max), peak_entries:($cells | get guards.peak_entries | math max)}
    }
}
