# Extract the two frozen discovery-001 model outputs, not a qualification.
use std assert

def extract [lines: list<string>, marker: string, expected: string] {
    let raw = ($lines | where {|s| $s | str contains $marker } | each {|s|
        let parts = ($s | split row $marker)
        assert (($parts | length) == 2)
        $parts.1
    } | sort | str join (char newline))
    let content = $raw + (char newline)
    assert (($content | hash sha256) == $expected) $"Wrong or incomplete ($marker) evidence for discovery 001"
    $content
}

def main [log: path, output: path] {
    let files = "docs/research/discovery-001"
    let interval = (open ($files | path join interval.json))
    let placement = (open ($files | path join placement.json))
    let plan = (open --raw docs/research/discovery-protocol.md | hash sha256)
    assert ($plan == $interval.change.plan_sha256)
    assert ($plan == $placement.change.plan_sha256)
    let log_lines = (open --raw $log | lines)
    let trace = (extract $log_lines "discovery-trace " $interval.evidence_sha256)
    let moves = (extract $log_lines "discovery-placement " $placement.evidence_sha256)
    let rows = ($trace | lines | each { from json })
    assert (($rows | length) == 57)
    for row in $rows {
        assert ($row.answered == ($row.fault == "None"))
        for field in [owners mutations decisions adaptive_contacts adaptive_depth eager_depth eager_extra_slots fallback_slots] {
            assert (($row.shared | get $field) == ($row.batched | get $field))
        }
        for field in [retained served prep_updates] {
            assert (($row.batched | get $field) <= ($row.shared | get $field))
        }
    }
    let lagged = ($rows | where {|r| $r.answered and $r.shared.adaptive_depth > 0 })
    assert (($lagged | length) == 18)
    let costs = ($moves | lines | each { from json } | where {|r| $r.case != "exhaustive-small-traces" })
    assert (($costs | length) == 4)
    for shape in $costs {
        for price in $shape.prices {
            let best = ([$price.stay $price.reactive_last_access $price.reactive_two_consecutive $price.best_fixed.cost] | math min)
            assert (($best - $price.oracle_offline) == $price.oracle_headroom)
        }
    }
    assert (not ($output | path exists)) "use a fresh destination"
    mkdir $output
    $trace | save ($output | path join trace.ndjson)
    $moves | save ($output | path join placement.ndjson)
    {
        answered: ($rows | where answered == true | length)
        refused: ($rows | where answered == false | length)
        shared_records: ($lagged | get shared.retained | math sum)
        batched_records: ($lagged | get batched.retained | math sum)
        placement_shapes_with_margin: ($costs | where {|r| $r.prices | all {|p| $p.oracle_headroom > 0 }} | get case)
    }
}
