# Paired diagnostic assessment, not a production or maintenance gate.

def require [condition: bool, error: string] {
    if not $condition { error make {msg: $error} }
}

def pair [cells: table] {
    let off_cells = ($cells | where load_arm == off)
    let on_cells = ($cells | where load_arm == on)
    require ((($off_cells | length) == 1) and (($on_cells | length) == 1)) "each pair needs one load-off and one load-on cell"
    let off = $off_cells.0
    let on = $on_cells.0
    let measured = ($off.error == null and $on.error == null and $off.sync != null and $on.sync != null and $off.pressure_complete and $on.pressure_complete)
    let delivered = (($on.load? | default {} | get -o delivery_admissible) == true)
    let admissible = $measured and $delivered
    let positive = if $admissible {
        ($on.timing.p99_durable_ns > $off.timing.p99_durable_ns) and ($on.timing.stall_count > $off.timing.stall_count)
    } else {
        false
    }
    {
        repeat: $off.repeat,
        admissible: $admissible,
        durable_p99_and_stalls_increased: $positive,
        reason: (if not $measured { "unmatched timing, sync or pressure evidence" } else if not $delivered { "fewer than half of the offered writes completed" } else { null }),
        off: (arm $off),
        on: (arm $on),
    }
}

def arm [cell: record] {
    {
        error: $cell.error,
        p99_durable_ns: ($cell | get -o timing.p99_durable_ns),
        longest_durable_ns: ($cell | get -o timing.longest_durable_ns),
        stalls: ($cell | get -o timing.stall_count),
        device_in_flight_max: ($cell | get -o sync.window_pressure.max_device_in_flight),
        io_full_pct_max: ($cell | get -o sync.window_pressure.max_io_full_pct),
        load_completed: ($cell | get -o load.completed_in_window),
        load_planned: ($cell | get -o load.planned),
        load_bytes: ($cell | get -o load.completed_payload_bytes),
    }
}

def main [evidence: path] {
    let run = (open $evidence)
    require ($run.schema == "qoredb-write-evidence/by-span/v1" and not $run.promotion_eligible) "expected the non-promotion span projection"
    require ((($run.cells | length) == 16) and ($run.cells | all {|cell| $cell.lane == "off" and $cell.load_arm in ["on" "off"] and $cell.repeat in [0 1 2 3]})) "expected sixteen load diagnostic cells"
    let modes = ($run.cells | group-by recovery_mode | transpose recovery_mode cells | sort-by recovery_mode)
    require ((($modes.recovery_mode | sort) == ["allocator_snapshot" "scan"]) and ($modes | all {|mode| ($mode.cells | length) == 8})) "expected four pairs per recovery mode"
    let results = ($modes | each {|mode|
        let pairs = ($mode.cells | group-by repeat | transpose repeat cells | each {|group| pair $group.cells} | sort-by repeat)
        require ((($pairs | length) == 4)) "missing matched repeat"
        let positive = ($pairs | where durable_p99_and_stalls_increased | length)
        {
            recovery_mode: $mode.recovery_mode,
            admissible_pairs: ($pairs | where admissible | length),
            positive_pairs: $positive,
            repeatable_local_effect: ($positive >= 3),
            pairs: $pairs,
        }
    })
    {schema: "qoredb-sync-load-assessment/v1", claim: "none", promotion_eligible: false, required_positive_pairs: 3, minimum_completed_fraction: 0.5, results: $results} | to json
}
