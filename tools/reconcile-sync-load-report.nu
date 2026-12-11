# Reconcile the early sync-load reporter's per-matrix name check without
# changing any recorded cell or granting promotion authority.

def main [file: path] {
    let raw = (open --raw $file)
    let report = ($raw | from json)
    let failed = ($report.controls | where {|control| not $control.ok} | get name)
    if $report.schema != "qoredb-sync-load-study/v1" or $report.claim != "none" or $report.promotion_eligible or $report.ok or $failed != ["unique_cell_names"] {
        error make {msg: "expected only the known repeated-name refusal"}
    }

    let repeats = $report.config.repeats
    if $repeats < 1 or $repeats > 20 or ($report.cells | length) != $repeats * 4 or ($report.repeats | length) != $repeats {
        error make {msg: "incomplete repeated load matrix"}
    }
    let names = ["scan_load_off" "scan_load_on" "allocator_snapshot_load_off" "allocator_snapshot_load_on"]
    for repeat in 0..<$repeats {
        let expected = (0..3 | each {|index| $names | get (($index + $repeat) mod 4)})
        let cells = ($report.cells | where repeat == $repeat)
        let launch = ($report.repeats | where repeat == $repeat)
        if $cells.cell != $expected or ($launch | length) != 1 or $launch.0.launch_order != $expected {
            error make {msg: $"missing or duplicated cell identity in repeat ($repeat)"}
        }
        if not ($cells | all {|cell|
            $cell.cell == $"($cell.recovery_mode)_load_($cell.load_arm)" and $cell.lane == "off" and $cell.audit.pages == 0 and $cell.eligible and $cell.bounded and $cell.oracle_ok and $cell.load_ok and $cell.error_count == 0 and $cell.input_digest == $report.config.input_digest and $cell.completed_ops == $report.config.offered_cycles * $report.config.ops_per_cycle
        }) {
            error make {msg: $"incomplete or unverified work in repeat ($repeat)"}
        }
    }

    $report
    | update controls {|row|
        $row.controls | each {|check|
            if $check.name == "unique_cell_names" { $check | update ok true | update detail null } else { $check }
        }
    }
    | update ok true
    | insert reconciliation {
        original_report_sha256: ($raw | hash sha256),
        control: "unique_cell_names",
        identity: ["repeat" "cell"],
        measured_rows_unchanged: true,
    }
    | to json
}
