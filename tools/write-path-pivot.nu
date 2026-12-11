#!/usr/bin/env nu
# Offline model of the frozen journal-bundle contrast. Verify the input
# against its archive manifest first; see docs/write-path-pivot.md.

export const PERIOD_NS = 8_000_000
export const OFFERED = 130
export const ROTATE_EVERY = 4
export const PUBLICATIONS = 65
export const ROTATIONS = 32
export const COLD_SEED = 1024
export const RECOVERED_HEAD = 1154
export const REPLAY_RECORDS = 6
export const MAX_RECORDS = 8
export const ACK_P99_BUDGET_NS = 40_000_000
export const ACK_WORK_NS = 130 * 8_000_000
export const HEADROOM_NS_PER_ACK = 7_200_000
export const HEADROOM_WORK_NS = 130 * 7_200_000
export const FUSED_PAIR_SYNC_NS = 6_000_000
export const MAX_DELTA_BYTES = 1_048_576
export const BUNDLE_HEADER_BYTES = 52

export const PHASE_NAMES = [
    "payload" "catalog_commit" "redo_encoding" "journal" "root"
    "payload_file_sync" "payload_dir_sync" "journal_file_sync" "journal_dir_sync"
    "root_file_sync" "root_dir_sync"
]
export const REPLAY_SCENARIOS = ["same_trace" "share_payload" "without_payload_sync" "without_rotation"]
const CREDIBLE_LOCAL = ["share_payload"]

def reject [msg: string] {
    error make {msg: $"write-path-pivot: ($msg)"}
}

export def req [value: any, name: string, where: string] {
    if not (($value | describe) | str starts-with "record") { reject $"($where): expected a record for ($name), got ($value | describe)" }
    if not (($value | columns) | any {|column| $column == $name}) {
        reject $"($where): missing field ($name)"
    }
    $value | get $name
}

export def need_int [value: any, what: string] {
    if ($value | describe) != "int" { reject $"($what) must be an integer, got ($value | describe)" }
    if $value < 0 { reject $"($what) must be non-negative, got ($value)" }
    $value
}

export def nearest_rank [values: list] {
    let n = ($values | length)
    if $n == 0 { return null }
    let index = (((99 * $n) + 99) // 100) - 1
    $values | sort | get $index
}

# Per-publication phase ledger, with calls and durations range-checked.
export def phase_map [publication: record, label: string] {
    let phases = (req $publication "phases" $label)
    $PHASE_NAMES | each {|name|
        let raw = (req $phases $name $"($label) phases")
        {
            name: $name
            calls: (need_int (req $raw "calls" $"($label) phases.($name)") $"($label) phases.($name).calls")
            ns: (need_int (req $raw "ns" $"($label) phases.($name)") $"($label) phases.($name).ns")
        }
    }
}

export def phase [phases: list, name: string] {
    $phases | where {|entry| $entry.name == $name} | first
}

export def total_ns [phases: list, names: list] {
    $names | each {|name| (phase $phases $name).ns} | math sum
}

# Mirror of write_study::verify::check_phase_objects for a checkpoint arm.
export def check_phases [publication: record, mode: string, label: string, service_ns: int] {
    let phases = (phase_map $publication $label)
    let journal_objects = (if $mode == "bundle" { 1 } else { 2 })
    let expected = [
        {name: "payload", calls: 2} {name: "catalog_commit", calls: 2}
        {name: "redo_encoding", calls: 2} {name: "journal", calls: $journal_objects}
        {name: "root", calls: 1} {name: "payload_file_sync", calls: 4}
        {name: "payload_dir_sync", calls: 4} {name: "journal_file_sync", calls: $journal_objects}
        {name: "journal_dir_sync", calls: $journal_objects} {name: "root_file_sync", calls: 1}
        {name: "root_dir_sync", calls: 1}
    ]
    for entry in $expected {
        let got = (phase $phases $entry.name).calls
        if $got != $entry.calls { reject $"($label): ($entry.name).calls = ($got), expected ($entry.calls)" }
    }
    let top = (total_ns $phases ["payload" "catalog_commit" "redo_encoding" "journal" "root"])
    if $top > $service_ns { reject $"($label): phase total ($top)ns exceeds recorded service ($service_ns)ns" }
    let nested = [
        {outer: "payload", inner: ["payload_file_sync" "payload_dir_sync"]}
        {outer: "journal", inner: ["journal_file_sync" "journal_dir_sync"]}
        {outer: "root", inner: ["root_file_sync" "root_dir_sync"]}
    ]
    for entry in $nested {
        let inner = (total_ns $phases $entry.inner)
        let outer = (phase $phases $entry.outer).ns
        if $inner > $outer { reject $"($label): ($entry.outer) sync time ($inner)ns exceeds ($entry.outer) ($outer)ns" }
    }
    {service_ns: $service_ns, phases: $phases}
}

# Shape and causal order of the 65 published size-2 groups.
export def check_publications [trace: record, mode: string, label: string] {
    let publications = (req $trace "publications" $label)
    if ($publications | length) != $PUBLICATIONS {
        reject $"($label): ($publications | length) publications, expected ($PUBLICATIONS) size-2 groups"
    }
    let header = (if $mode == "bundle" { $BUNDLE_HEADER_BYTES } else { 0 })
    mut previous_end = 0
    for position in 0..<($publications | length) {
        let publication = ($publications | get $position)
        let where = $"($label) publication ($position)"
        let index = (need_int (req $publication "index" $where) $"($where).index")
        if $index != ($position * 2) { reject $"($where): index ($index), expected (($position * 2))" }
        let size = (need_int (req $publication "size" $where) $"($where).size")
        if $size != 2 { reject $"($where): size ($size), expected 2" }
        let ready = (need_int (req $publication "ready_ns" $where) $"($where).ready_ns")
        let requested = (need_int (req $publication "wait_requested_ns" $where) $"($where).wait_requested_ns")
        let start = (need_int (req $publication "start_ns" $where) $"($where).start_ns")
        let end = (need_int (req $publication "end_ns" $where) $"($where).end_ns")
        if (req $publication "refusal" $where) != null { reject $"($where): refusal present; the frozen contrast publishes every offer" }
        let receipts = (req $publication "receipts" $where)
        let sequence = ($COLD_SEED + $index + 1)
        if ($receipts | get sequence) != [$sequence ($sequence + 1)] or ($receipts | get events) != [2 2] {
            reject $"($where): unexpected receipts for sequences ($sequence) and ($sequence + 1)"
        }
        let journal_bytes = (req $publication "journal_bytes" $where)
        if ($journal_bytes | length) != 2 { reject $"($where): ($journal_bytes | length) journal sizes, expected 2" }
        for bytes in $journal_bytes {
            let value = (need_int $bytes $"($where).journal_bytes")
            if $value <= $header or $value > ($MAX_DELTA_BYTES + $header) { reject $"($where): journal record ($value) bytes outside the encoded bound" }
        }
        if $ready < ($index * $PERIOD_NS) { reject $"($where): ready ($ready)ns precedes its due ($index * $PERIOD_NS)ns" }
        if $ready < $previous_end { reject $"($where): ready ($ready)ns precedes the previous finish ($previous_end)ns" }
        let second_due = (($index + 1) * $PERIOD_NS)
        let expected_wait = ([0 ($second_due - $ready)] | math max)
        if $requested != $expected_wait { reject $"($where): wait_requested_ns ($requested), expected ($expected_wait)" }
        if $start < ($ready + $requested) { reject $"($where): start ($start)ns precedes ready plus requested wait" }
        if $start < (($index + $size - 1) * $PERIOD_NS) { reject $"($where): start ($start)ns precedes the last member's due" }
        if $start < $previous_end { reject $"($where): start ($start)ns precedes the previous finish ($previous_end)ns" }
        if $end < $start { reject $"($where): end ($end)ns precedes start ($start)ns" }
        check_phases $publication $mode $where ($end - $start) | ignore
        $previous_end = $end
    }
    $previous_end
}

# Rotations after every fourth ACK, serialized against the group they follow.
export def check_rotations [trace: record, publications: list, label: string] {
    let rotations = (req $trace "rotations" $label)
    if ($rotations | length) != $ROTATIONS {
        reject $"($label): ($rotations | length) rotations, expected ($ROTATIONS) after every fourth ACK"
    }
    mut last_end = 0
    for position in 0..<($rotations | length) {
        let rotation = ($rotations | get $position)
        let where = $"($label) rotation ($position)"
        let after = (need_int (req $rotation "after_offer" $where) $"($where).after_offer")
        if $after != (($position * $ROTATE_EVERY) + $ROTATE_EVERY - 1) {
            reject $"($where): after_offer ($after), expected ((($position * $ROTATE_EVERY) + $ROTATE_EVERY - 1))"
        }
        let start = (need_int (req $rotation "start_ns" $where) $"($where).start_ns")
        let end = (need_int (req $rotation "end_ns" $where) $"($where).end_ns")
        if $end < $start { reject $"($where): end ($end)ns precedes start ($start)ns" }
        if (need_int (req $rotation "checkpoint_bytes" $where) $"($where).checkpoint_bytes") < 1 { reject $"($where): empty checkpoint" }
        let owner = ($publications | where {|group| ($group.index <= $after) and ($after < ($group.index + $group.size))} | first)
        if $owner == null { reject $"($where): no publication owns offer ($after)" }
        if $start < ($owner | get end_ns) {
            reject $"($where): rotation starts ($start)ns before its group ends (($owner | get end_ns))ns"
        }
        let next = ($publications | where {|group| $group.index > $after} | first)
        if $next != null and ($next | get ready_ns) < $end {
            reject $"($where): next group is ready before rotation ends ($end)ns"
        }
        $last_end = $end
    }
    $last_end
}

export def check_recovery [recovery: record, trace: record, cold: int, label: string] {
    let verified = (need_int (req $recovery "verified_acks" $label) $"($label) recovery.verified_acks")
    if $verified != $OFFERED { reject $"($label): recovered ($verified) acknowledgements, expected ($OFFERED)" }
    let head = (need_int (req $recovery "recovered_head" $label) $"($label) recovery.recovered_head")
    if $head != ($cold + $verified) { reject $"($label): recovered head ($head), expected cold seed plus acks (($cold + $verified))" }
    if $head != $RECOVERED_HEAD { reject $"($label): recovered head ($head), expected ($RECOVERED_HEAD)" }
    let oldest = (need_int (req $trace "oldest_through" $label) $"($label) trace.oldest_through")
    let records = (need_int (req $recovery "replay_records" $label) $"($label) recovery.replay_records")
    if $records != ($verified - $oldest) {
        reject $"($label): ($records) replayed records, expected ($verified - $oldest) beyond oldest ($oldest)"
    }
    if $records != $REPLAY_RECORDS or $records > $MAX_RECORDS {
        reject $"($label): ($records) replayed records, expected ($REPLAY_RECORDS) within the ($MAX_RECORDS)-record cap"
    }
    let bytes = ($trace.publications | last ($records // 2) | get journal_bytes | flatten | math sum)
    if (need_int (req $recovery "replay_bytes" $label) $"($label) recovery.replay_bytes") != $bytes {
        reject $"($label): replayed bytes do not match the required journal records"
    }
    let newest = (need_int (req $trace "newest_generation" $label) $"($label) trace.newest_generation")
    if (need_int (req $recovery "newest_removed" $label) $"($label) recovery.newest_removed") != $newest {
        reject $"($label): removed checkpoint does not match the newest generation ($newest)"
    }
    if (need_int (req $recovery "recovered_generation" $label) $"($label) recovery.recovered_generation") != ($newest - 1) {
        reject $"($label): recovered generation is not the one before the newest ($newest)"
    }
}

# One arm: frozen shape, phase ledger, rotation order, and recovery.
export def validate_arm [row: record, pair: int] {
    let trace = (req $row "trace" $"pair ($pair) row")
    let mode = (req $trace "mode" $"pair ($pair) trace")
    if not ($mode in ["pair" "bundle"]) { reject $"pair ($pair): unknown arm mode ($mode)" }
    let label = $"pair ($pair) ($mode)"
    let cold = (need_int (req $row "cold_transactions" $"pair ($pair) row") $"($label) cold_transactions")
    if $cold != $COLD_SEED { reject $"($label): cold seed ($cold), expected ($COLD_SEED)" }
    if (need_int (req $trace "offered" $label) $"($label) offered") != $OFFERED { reject $"($label): offer count is not ($OFFERED)" }
    let publications = (req $trace "publications" $label)
    let last_end = (check_publications $trace $mode $label)
    let rotation_end = (check_rotations $trace $publications $label)
    let elapsed = (need_int (req $trace "elapsed_ns" $label) $"($label) elapsed_ns")
    if $elapsed < ([$last_end $rotation_end] | math max) { reject $"($label): elapsed ($elapsed)ns precedes its last recorded event" }
    if (need_int (req $trace "tip" $label) $"($label) tip") != $OFFERED { reject $"($label): tip does not hold every offered record" }
    if (need_int (req $trace "oldest_through" $label) $"($label) oldest_through") != (($ROTATIONS - 1) * $ROTATE_EVERY) {
        reject $"($label): oldest_through does not match 32 serialized rotations"
    }
    if (need_int (req $trace "newest_generation" $label) $"($label) newest_generation") != (($OFFERED // $ROTATE_EVERY) + 1) {
        reject $"($label): newest generation does not follow the rotation count"
    }
    check_recovery (req $row "recovery" $"pair ($pair) row") $trace $cold $label
    let latencies = ($publications | each {|group|
        0..<($group | get size) | each {|member| ($group | get end_ns) - ((($group | get index) + $member) * $PERIOD_NS)}
    } | flatten)
    let rotations = (req $trace "rotations" $label)
    {
        mode: $mode
        service_ns: ($publications | each {|group| ($group | get end_ns) - ($group | get start_ns)} | math sum)
        rotation_ns: ($rotations | each {|rotation| ($rotation | get end_ns) - ($rotation | get start_ns)} | math sum)
        ack_p99_ns: (nearest_rank $latencies)
        publications: $publications
        rotations: $rotations
    }
}

# Parse and validate the caller-provided evidence file.
export def load_evidence [path: string] {
    if not ($path | path exists) { reject $"evidence path not found: ($path)" }
    if ($path | path type) != "file" { reject $"evidence is not a regular file: ($path)" }
    let raw = (open --raw $path)
    let lines = ($raw | lines | where {|line| not (($line | str trim) | is-empty)})
    if ($lines | length) != 6 {
        reject $"expected 6 rows from 3 pairs x pair/bundle arms, found ($lines | length); refusing smoke, partial, or extra evidence"
    }
    let rows = ($lines | each {|line|
        try { $line | from json } catch { reject $"evidence line is not JSON: ($line | str substring 0..<40)" }
    })
    let pairs = ($rows | each {|row|
        req $row "pair" "evidence row"
    })
    for pair in $pairs {
        if not ($pair in [1 2 3]) { reject $"evidence row has pair ($pair), expected 1..3" }
    }
    for row in $rows {
        if (req $row "full" "evidence row") != true { reject "evidence is not a full contrast run (smoke evidence is not modeled)" }
        if (need_int (req $row "cold_transactions" "evidence row") "cold_transactions") != $COLD_SEED {
            reject $"cold seed does not match ($COLD_SEED)"
        }
    }
    let grouped = (1..3 | each {|pair|
        let mine = ($rows | where {|row| ($row | get pair) == $pair})
        if ($mine | length) != 2 { reject $"pair ($pair): ($mine | length) arms, expected exactly one pair and one bundle arm" }
        let modes = ($mine | each {|row| req (req $row "trace" $"pair ($pair)") "mode" $"pair ($pair) trace"})
        if ($modes | sort) != ["bundle" "pair"] {
            reject $"pair ($pair): arms ($modes | str join ', '), expected one pair and one bundle arm"
        }
        let first = (if ($pair mod 2) == 1 { "pair" } else { "bundle" })
        for row in $mine {
            if (req $row "first" $"pair ($pair) row") != $first { reject $"pair ($pair): run order must start with ($first)" }
        }
        let arms = ($mine | each {|row| validate_arm $row $pair})
        {pair: $pair, first: $first, arms: $arms}
    })
    {rows: $rows, pairs: $grouped, firsts: ($grouped | get first)}
}

# Service per published group: recorded end-start minus the stated sync stage(s).
export def scenario_service [publication: record, mode: string, pct: int = 0] {
    let phases = (req $publication "phases" "publication")
    let payload = ((req $phases "payload_file_sync" "phases").ns + (req $phases "payload_dir_sync" "phases").ns)
    let journal = ((req $phases "journal_file_sync" "phases").ns + (req $phases "journal_dir_sync" "phases").ns)
    let root = ((req $phases "root_file_sync" "phases").ns + (req $phases "root_dir_sync" "phases").ns)
    let raw = ((req $publication "end_ns" "publication") - (req $publication "start_ns" "publication"))
    mut service = $raw
    if $mode == "share_payload" { $service = ($raw - (($payload * 3) // 4)) }
    if $mode == "without_payload_sync" { $service = ($raw - $payload) }
    if $mode == "fused_publication" { $service = ($raw - $payload - $journal - $root + $FUSED_PAIR_SYNC_NS) }
    if $mode == "payload_reduction" { $service = ($raw - (($payload * $pct) // 100)) }
    if $service < 0 { reject $"scenario ($mode): service would be negative" }
    $service
}

# Idealized arrival replay. Rotations stay serialized after every fourth ACK.
export def replay [publications: list, rotations: list, mode: string, pct: int = 0] {
    mut previous_finish = 0
    mut service_ns = 0
    mut rotation_ns = 0
    mut latencies = []
    for position in 0..<($publications | length) {
        let publication = ($publications | get $position)
        let service = (scenario_service $publication $mode $pct)
        let rotation = (if $position == 0 {
            0
        } else if $mode == "without_rotation" {
            0
        } else {
            let previous = ($publications | get ($position - 1))
            if ((($previous | get index) + ($previous | get size)) mod $ROTATE_EVERY) == 0 {
                let after = ((($previous | get index) + ($previous | get size)) - 1)
                let match = ($rotations | where {|rotation| ($rotation | get after_offer) == $after} | first)
                if $match == null { reject $"replay: missing rotation after offer ($after)" }
                ($match | get end_ns) - ($match | get start_ns)
            } else { 0 }
        })
        let due = ((($publication | get index) + ($publication | get size) - 1) * $PERIOD_NS)
        let start = ([$due ($previous_finish + $rotation)] | math max)
        let finish = ($start + $service)
        for member in 0..<($publication | get size) {
            $latencies = ($latencies | append ($finish - ((($publication | get index) + $member) * $PERIOD_NS)))
        }
        $service_ns = ($service_ns + $service)
        $rotation_ns = ($rotation_ns + $rotation)
        $previous_finish = $finish
    }
    {
        ack_p99_ns: (nearest_rank $latencies)
        work_ns: ($service_ns + $rotation_ns)
        service_ns: $service_ns
        rotation_ns: $rotation_ns
    }
}

export def with_gates [result: record] {
    let p99 = ($result | get ack_p99_ns)
    let work = ($result | get work_ns)
    $result
    | insert within_ack_budget ($p99 <= $ACK_P99_BUDGET_NS)
    | insert meets_headroom_gate (($p99 <= $ACK_P99_BUDGET_NS) and ($work <= $HEADROOM_WORK_NS))
}

export def reduction_passes [publications: list, rotations: list, pct: int] {
    let result = (replay $publications $rotations "payload_reduction" $pct)
    (($result | get ack_p99_ns) <= $ACK_P99_BUDGET_NS) and (($result | get work_ns) < $ACK_WORK_NS)
}

# Smallest integer 0..100 cutting that much payload-sync time and passing both
# the ACK p99 budget and the 130 x 8 ms serial work budget; null when none does.
export def min_payload_reduction_percent [publications: list, rotations: list] {
    if not (reduction_passes $publications $rotations 100) { return null }
    mut low = 0
    mut high = 100
    while $low < $high {
        let middle = (($low + $high) // 2)
        if (reduction_passes $publications $rotations $middle) {
            $high = $middle
        } else {
            $low = ($middle + 1)
        }
    }
    $low
}

export def pair_report [grouped: record] {
    let pair = ($grouped | get pair)
    let bundle = ($grouped.arms | where {|arm| $arm.mode == "bundle"} | first)
    let publications = ($bundle | get publications)
    let rotations = ($bundle | get rotations)
    let observed = (with_gates {
        ack_p99_ns: ($bundle | get ack_p99_ns)
        work_ns: (($bundle | get service_ns) + ($bundle | get rotation_ns))
        service_ns: ($bundle | get service_ns)
        rotation_ns: ($bundle | get rotation_ns)
    })
    let scenarios = ($REPLAY_SCENARIOS | each {|mode| {mode: $mode, result: (with_gates (replay $publications $rotations $mode))}})
    let fused = (with_gates (replay $publications $rotations "fused_publication") | insert hypothetical true)
    let min_percent = (min_payload_reduction_percent $publications $rotations)
    let min_result = (if ($min_percent | describe) == "nothing" {
        null
    } else {
        with_gates (replay $publications $rotations "payload_reduction" $min_percent)
    })
    mut scenario_record = {}
    for entry in $scenarios {
        $scenario_record = ($scenario_record | insert ($entry | get mode) ($entry | get result))
    }
    {
        pair: $pair
        first: ($grouped | get first)
        observed: $observed
        scenarios: ($scenario_record | insert fused_publication $fused)
        min_payload_reduction_percent: $min_percent
        min_payload_reduction: $min_result
    }
}

export def build [path: string] {
    let evidence = (load_evidence $path)
    let reports = ($evidence.pairs | each {|grouped| pair_report $grouped})
    let observed = ($reports | each {|report| $report.observed})
    let observed_misses = ($observed | where {|entry| not ($entry | get within_ack_budget)} | length)
    let local = ($reports | each {|report|
        $CREDIBLE_LOCAL | each {|mode|
            let result = ($report.scenarios | get $mode)
            {
                pair: ($report | get pair)
                scenario: $mode
                ack_p99_ns: ($result | get ack_p99_ns)
                work_ns: ($result | get work_ns)
                meets_headroom_gate: ($result | get meets_headroom_gate)
            }
        }
    } | flatten)
    let local_passes = ($local | where {|entry| $entry.meets_headroom_gate})
    let fused_passes = ($reports | where {|report| ($report.scenarios.fused_publication | get meets_headroom_gate)} | length)
    let classification = (if ($observed_misses == 3) and (($local_passes | length) == 0) {
        "pivot_architecture"
    } else {
        "no_pivot_verdict"
    })
    {
        schema: "qoredb/write-path-pivot/v1"
        evidence: {
            path: $path
            authentication: "caller must verify the source manifest"
            rows: ($evidence.rows | length)
            pairs: ($evidence.pairs | length)
            arms_per_pair: 2
            cold_transactions: $COLD_SEED
            full: true
            run_order: ($evidence.firsts)
            publications_per_arm: $PUBLICATIONS
            rotations_per_arm: $ROTATIONS
            recovered_acks: $OFFERED
            replay_records: $REPLAY_RECORDS
            recovered_head: $RECOVERED_HEAD
        }
        gates: {
            ack_p99_ns: $ACK_P99_BUDGET_NS
            work_ns: $ACK_WORK_NS
            period_ns: $PERIOD_NS
            headroom_ns_per_ack: $HEADROOM_NS_PER_ACK
            headroom_work_ns: $HEADROOM_WORK_NS
            fused_pair_sync_ns: $FUSED_PAIR_SYNC_NS
        }
        pairs: $reports
        absolute_observed: {
            ack_p99_ns: ($observed | each {|entry| $entry | get ack_p99_ns})
            work_ns: ($observed | each {|entry| $entry | get work_ns})
            within_ack_budget: ($observed | each {|entry| $entry | get within_ack_budget})
            pairs_missing_ack_budget: $observed_misses
        }
        credible_local: {
            scenarios: $CREDIBLE_LOCAL
            evaluations: $local
            headroom_passes: ($local_passes | length)
            misses_headroom_across_evidence: (($local_passes | length) == 0)
        }
        fused_publication: {
            hypothetical: true
            headroom_passes: $fused_passes
            separate_from_classification: true
        }
        classification: $classification
        qualification_evidence: false
        archive_updated: false
    }
}

export def main [evidence: string] {
    print (build $evidence | to json)
}
