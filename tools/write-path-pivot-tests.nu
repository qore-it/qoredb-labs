#!/usr/bin/env nu
# Offline model tests. Pass the manifest-verified trace path.

use ./write-path-pivot.nu *

const EXPECTED_OBSERVED = [695454639 683958075 730368228]
const EXPECTED_SAME = [694395698 682925872 729177762]
const EXPECTED_SHARE_PAYLOAD = [171494158 160894951 192733374]
const EXPECTED_WITHOUT_PAYLOAD = [32763864 25908433 30354256]
const EXPECTED_WITHOUT_ROTATION = [251358583 247764380 288608952]
const EXPECTED_FUSED = [23567934 22053352 21850634]
const EXPECTED_MIN_REDUCTION = [97 95 99]

def assert [condition: bool, name: string] {
    if not $condition { error make {msg: $"FAIL: ($name)"} }
    print $"ok - ($name)"
}

def assert_eq [actual: any, expected: any, name: string] {
    if $actual != $expected {
        error make {msg: $"FAIL: ($name): got ($actual | to nuon), expected ($expected | to nuon)"}
    }
    print $"ok - ($name)"
}

def expect_error [tool: string, file: string, fragment: string, name: string] {
    let run = (^nu $tool $file | complete)
    assert ($run.exit_code != 0) $"($name): rejected with non-zero exit"
    assert (($run.stderr | str contains $fragment)) $"($name): stderr names ($fragment)"
}

def run_cli [tool: string, file: string] {
    let run = (^nu $tool $file | complete)
    if $run.exit_code != 0 { error make {msg: $"FAIL: CLI failed: ($run.stderr)"} }
    $run.stdout | from json
}

# Synthetic publication with a complete, internally consistent phase ledger.
def synthetic_publication [
    --index: int = 0
    --ready: int = 0
    --start: int = 8_000_000
    --service: int = 14_000_000
    --payload-ns: int = 1_001_100
    --payload-file: int = 1_000_000
    --payload-dir: int = 1_000
    --journal-ns: int = 600_000
    --journal-file: int = 500_000
    --journal-dir: int = 1_000
    --root-ns: int = 301_000
    --root-file: int = 300_000
    --root-dir: int = 1_000
    --journal-calls: int = 2
    --payload-file-calls: int = 4
] {
    {
        index: $index
        size: 2
        ready_ns: $ready
        wait_requested_ns: 0
        start_ns: $start
        end_ns: ($start + $service)
        receipts: [{events: 2} {events: 2}]
        refusal: null
        journal_bytes: [13_512 10_788]
        phases: {
            payload: {calls: 2, ns: $payload_ns}
            catalog_commit: {calls: 2, ns: 100}
            redo_encoding: {calls: 2, ns: 100}
            journal: {calls: $journal_calls, ns: $journal_ns}
            root: {calls: 1, ns: $root_ns}
            payload_file_sync: {calls: $payload_file_calls, ns: $payload_file}
            payload_dir_sync: {calls: 4, ns: $payload_dir}
            journal_file_sync: {calls: $journal_calls, ns: $journal_file}
            journal_dir_sync: {calls: $journal_calls, ns: $journal_dir}
            root_file_sync: {calls: 1, ns: $root_file}
            root_dir_sync: {calls: 1, ns: $root_dir}
        }
    }
}

def rejects [closure: closure, fragment: string, name: string] {
    let caught = (try {
        do $closure
        false
    } catch {|error|
        ($error.msg | str contains $fragment) or (($error | to nuon) | str contains $fragment)
    })
    assert $caught $"($name): rejected with ($fragment)"
}

def saves [rows: list, file: string] {
    $rows | each {|row| $row | to json -r} | str join (char newline) | save $file
    $rows | length
}

def run_tests [evidence: string, work: string, tool: string] {
    print "phase math"
    let pair_pub = (synthetic_publication)
    let bundle_pub = (synthetic_publication --journal-calls 1)
    check_phases $pair_pub "pair" "pair arm" 14_000_000 | ignore
    print "ok - pair phase ledger accepted"
    check_phases $bundle_pub "bundle" "bundle arm" 14_000_000 | ignore
    print "ok - bundle phase ledger accepted"
    assert_eq ((phase (phase_map $pair_pub "pair arm") "journal").calls) 2 "control journals two objects"
    assert_eq ((phase (phase_map $bundle_pub "bundle arm") "journal").calls) 1 "bundled journals one object"
    rejects { check_phases (synthetic_publication --journal-calls 2) "bundle" "b" 14_000_000 } "journal.calls = 2, expected 1" "bundled arm with control journal calls"
    rejects { check_phases (synthetic_publication --payload-file-calls 3) "pair" "p" 14_000_000 } "payload_file_sync.calls = 3, expected 4" "wrong payload sync call count"
    rejects { check_phases (synthetic_publication --payload-ns 500_000) "pair" "p" 14_000_000 } "payload sync time" "payload sync exceeds payload phase"
    rejects { check_phases (synthetic_publication --root-ns 100_000) "pair" "p" 14_000_000 } "root sync time" "root sync exceeds root phase"
    let fat = (synthetic_publication | update phases.catalog_commit.ns 900_000_000)
    rejects { check_phases $fat "pair" "p" 14_000_000 } "phase total" "phase total exceeds service"

    print "serialized rotation replay"
    let pubs = [
        (synthetic_publication --index 0 --ready 0 --start 8_000_000 --service 14_000_000)
        (synthetic_publication --index 2 --ready 16_000_000 --start 24_000_000 --service 14_000_000)
        (synthetic_publication --index 4 --ready 32_000_000 --start 40_000_000 --service 14_000_000)
    ]
    let rotations = [{after_offer: 3, start_ns: 0, end_ns: 5_000_000, checkpoint_bytes: 10}]
    let serial = (replay $pubs $rotations "same_trace")
    assert_eq ($serial | get ack_p99_ns) 25_000_000 "rotation delays the following group"
    assert_eq ($serial | get work_ns) 47_000_000 "work sums service plus rotation"
    assert_eq ($serial | get rotation_ns) 5_000_000 "rotation time carried once"
    let flat = (replay $pubs $rotations "without_rotation")
    assert_eq ($flat | get ack_p99_ns) 22_000_000 "rotation removal lowers p99"
    assert_eq ($flat | get work_ns) 42_000_000 "rotation removal drops its work"
    assert_eq ($flat | get rotation_ns) 0 "rotation removal zeroes rotation time"
    assert_eq (nearest_rank (seq 1 130)) 129 "nearest-rank p99 index over 130 samples"
    assert_eq (nearest_rank (seq 1 6)) 6 "nearest-rank p99 index over six samples"
    let heavy = [
        (synthetic_publication --index 0 --ready 0 --start 8_000_000 --service 400_000_000 --payload-ns 10_000_000 --payload-file 9_999_000 --payload-dir 1_000)
        (synthetic_publication --index 2 --ready 16_000_000 --start 24_000_000 --service 400_000_000 --payload-ns 10_000_000 --payload-file 9_999_000 --payload-dir 1_000)
        (synthetic_publication --index 4 --ready 32_000_000 --start 40_000_000 --service 400_000_000 --payload-ns 10_000_000 --payload-file 9_999_000 --payload-dir 1_000)
    ]
    assert_eq (min_payload_reduction_percent $heavy $rotations) null "null when even a full payload cut misses both gates"

    print "modified evidence rejection"
    if not ($evidence | path exists) { error make {msg: $"FAIL: missing evidence ($evidence)"} }
    let rows = (open --raw $evidence | lines | each {|line| $line | from json})
    assert_eq ($rows | length) 6 "evidence parses to six rows"
    let five = ($rows | take 5)
    saves $five ($work | path join "five-rows.ndjson") | ignore
    expect_error $tool ($work | path join "five-rows.ndjson") "expected 6 rows" "partial evidence"
    let smoke = ($rows | each {|row| $row | update full false})
    saves $smoke ($work | path join "smoke.ndjson") | ignore
    expect_error $tool ($work | path join "smoke.ndjson") "smoke" "smoke evidence"
    let truncated = ($rows | update 2 {|row| $row | update trace.rotations {|whole| $whole.trace.rotations | take 31}})
    saves $truncated ($work | path join "missing-rotation.ndjson") | ignore
    expect_error $tool ($work | path join "missing-rotation.ndjson") "rotations, expected" "missing rotation"
    let early = ($rows | update 0 {|row| $row | update trace.rotations.0.start_ns 0})
    saves $early ($work | path join "early-rotation.ndjson") | ignore
    expect_error $tool ($work | path join "early-rotation.ndjson") "rotation starts" "rotation before its group"
    let inflated = ($rows | update 1 {|row| $row | update trace.publications.0.phases.payload_file_sync.ns 999_999_999})
    saves $inflated ($work | path join "phase-inflation.ndjson") | ignore
    expect_error $tool ($work | path join "phase-inflation.ndjson") "payload sync time" "phase duration inflation"
    let duplicate = ($rows | update 1 {|row| $row | update trace.mode "pair"})
    saves $duplicate ($work | path join "duplicate-arm.ndjson") | ignore
    expect_error $tool ($work | path join "duplicate-arm.ndjson") "arms pair, pair" "duplicated arm"
    let wrong_head = ($rows | update 3 {|row| $row | update recovery.recovered_head 1155})
    saves $wrong_head ($work | path join "wrong-head.ndjson") | ignore
    expect_error $tool ($work | path join "wrong-head.ndjson") "recovered head" "inconsistent recovered head"
    let unaligned = ($rows | update 0 {|row| $row | update trace.publications.0.index 1})
    saves $unaligned ($work | path join "shifted-index.ndjson") | ignore
    expect_error $tool ($work | path join "shifted-index.ndjson") "index 1, expected 0" "shifted publication index"
    saves ($rows | update 1.first "bundle") ($work | path join "wrong-order.ndjson") | ignore
    expect_error $tool ($work | path join "wrong-order.ndjson") "run order must start with pair" "inconsistent run order"
    saves ($rows | update 1.recovery.replay_bytes 1) ($work | path join "wrong-bytes.ndjson") | ignore
    expect_error $tool ($work | path join "wrong-bytes.ndjson") "replayed bytes" "inconsistent replay work"
    saves ($rows | update 1.trace.publications.0.receipts.0.sequence 0) ($work | path join "wrong-receipt.ndjson") | ignore
    expect_error $tool ($work | path join "wrong-receipt.ndjson") "unexpected receipts" "inconsistent receipt sequence"
    let missing = (^nu $tool ($work | path join "does-not-exist.ndjson") | complete)
    assert ($missing.exit_code != 0) "missing evidence path rejected"
    assert (($missing.stderr | str contains "not found")) "missing evidence path named"
    let bare = (^nu $tool | complete)
    assert ($bare.exit_code != 0) "missing positional argument rejected"
    let extra = (^nu $tool $evidence ($work | path join "extra.ndjson") | complete)
    assert ($extra.exit_code != 0) "extra positional argument rejected"

    print "archived trace model"
    let report = (run_cli $tool $evidence)
    assert_eq ($report | get schema) "qoredb/write-path-pivot/v1" "schema"
    assert_eq (($report | get evidence | get path)) $evidence "evidence path echoed"
    assert_eq (($report | get evidence | get rows)) 6 "evidence rows"
    assert_eq (($report | get evidence | get run_order)) ["pair" "bundle" "pair"] "alternating run order"
    assert_eq (($report | get pairs | get 1 | get first)) "bundle" "pair 2 bundled first"
    assert_eq (($report | get gates | get headroom_work_ns)) 936_000_000 "headroom work gate"
    assert_eq (($report | get gates | get work_ns)) 1_040_000_000 "trace work gate"
    assert_eq ($report.pairs | each {|pair| $pair.observed.ack_p99_ns}) $EXPECTED_OBSERVED "observed p99"
    assert_eq ($report.pairs | each {|pair| $pair.observed.service_ns}) [1271943541 1270008846 1307506219] "observed service"
    assert_eq ($report.pairs | each {|pair| $pair.scenarios.same_trace.ack_p99_ns}) $EXPECTED_SAME "same_trace p99"
    assert_eq ($report.pairs | each {|pair| $pair.scenarios.share_payload.ack_p99_ns}) $EXPECTED_SHARE_PAYLOAD "share_payload p99"
    assert_eq ($report.pairs | each {|pair| $pair.scenarios.without_payload_sync.ack_p99_ns}) $EXPECTED_WITHOUT_PAYLOAD "without_payload_sync p99"
    assert_eq ($report.pairs | each {|pair| $pair.scenarios.without_rotation.ack_p99_ns}) $EXPECTED_WITHOUT_ROTATION "without_rotation p99"
    assert_eq ($report.pairs | each {|pair| $pair.scenarios.fused_publication.ack_p99_ns}) $EXPECTED_FUSED "fused_publication p99"
    assert_eq ($report.pairs | each {|pair| $pair.min_payload_reduction_percent}) $EXPECTED_MIN_REDUCTION "minimum payload reduction"
    for pair in ($report | get pairs) {
        let observed = ($pair | get observed)
        assert_eq (($observed | get work_ns)) ((($observed | get service_ns)) + (($observed | get rotation_ns))) $"pair ($pair.pair) observed work is serial service plus rotation"
        for name in $REPLAY_SCENARIOS {
            let scenario = ($pair.scenarios | get $name)
            assert_eq (($scenario | get work_ns)) ((($scenario | get service_ns)) + (($scenario | get rotation_ns))) $"pair ($pair.pair) ($name) work decomposition"
        }
        assert (not ($observed | get meets_headroom_gate)) $"pair ($pair.pair) observed misses the headroom gate"
    }
    assert_eq (($report | get absolute_observed | get pairs_missing_ack_budget)) 3 "absolute observed misses the ACK budget everywhere"
    assert_eq $report.credible_local.scenarios ["share_payload"] "zero-cost ceilings are not credible local scenarios"
    assert_eq (($report | get credible_local | get headroom_passes)) 0 "no credible local scenario passes the modeled gate"
    assert_eq (($report | get credible_local | get misses_headroom_across_evidence)) true "credible local evidence misses across the archive"
    assert_eq (($report | get fused_publication | get headroom_passes)) 3 "fused hypothesis passes the modeled gate in every pair"
    assert_eq (($report | get fused_publication | get hypothetical)) true "fused feasibility is hypothetical"
    assert_eq (($report | get classification)) "pivot_architecture" "classification"
    assert_eq (($report | get qualification_evidence)) false "not qualification evidence"
    assert_eq (($report | get archive_updated)) false "no archive update"
    assert_eq (($report | get pairs | each {|pair| $pair.min_payload_reduction.meets_headroom_gate})) [false false false] "min reduction still misses headroom"

    print "PASS write-path-pivot"
}

def main [evidence: string] {
    let tool = ($env.CURRENT_FILE | path dirname | path join "write-path-pivot.nu")
    let work = (mktemp -d --tmpdir-path /tmp/opencode "write-path-pivot-tests.XXXXXX")
    try {
        run_tests $evidence $work $tool
    } catch {|err|
        error make {msg: $"($err.msg); test fixtures: ($work)"}
    }
    rm -r $work
}
