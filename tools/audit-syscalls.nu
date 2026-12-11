const AUTHORITY = "/store.qdb>"
const CALL = '^\s*(?:\d+\s+)?(?P<seconds>\d+)\.(?P<micros>\d{6})\s+(?P<call>fdatasync|fsync)\(\d+<(?P<authority>[^>]+)>\)\s+=\s+(?P<status>-?\d+).*?\s+<(?P<duration_s>\d+)\.(?P<duration_us>\d{6})>$'

def ns [seconds: string, micros: string] {
    (($seconds | into int) * 1_000_000_000) + (($micros | into int) * 1_000)
}

def main [report: path, ...traces: path] {
    let fixture = (open $report)
    if $fixture.schema != "qoredb-audit-study/v1" or not $fixture.ok or ($traces | is-empty) {
        error make {msg: "expected a complete traced audit study and its strace files"}
    }
    let calls = ($traces | each {|trace|
        open --raw $trace | lines | where {|line| $line | str contains $AUTHORITY} | each {|line|
            let parsed = ($line | parse --regex $CALL)
            if ($parsed | length) != 1 {
                error make {msg: $"unrecognized authority sync line in ($trace)"}
            }
            let row = $parsed.0
            let start = (ns $row.seconds $row.micros)
            let elapsed = (ns $row.duration_s $row.duration_us)
            {
                at_ns: $start,
                end_ns: ($start + $elapsed),
                duration_ns: $elapsed,
                authority: $row.authority,
                kind: $row.call,
                status: ($row.status | into int),
            }
        }
    } | flatten)

    $fixture.cells | each {|cell|
        let first = $cell.window.start_unix_ns
        let last = $cell.window.end_unix_ns
        if $first == null or $last == null or $last <= $first {
            error make {msg: $"no usable syscall-clock window for ($cell.cell)"}
        }
        let suffix = $"/repeat-($cell.repeat)-($cell.cell)/store.qdb"
        let matching = ($calls | where {|call| $call.authority | str ends-with $suffix})
        let inside = ($matching | where {|call| $call.at_ns >= $first and $call.end_ns <= $last})
        if ($inside | is-empty) {
            error make {msg: $"no authority sync calls inside the window for ($cell.cell)"}
        }
        let elapsed = $inside.duration_ns
        {
            cell: $cell.cell,
            repeat: $cell.repeat,
            writes: $cell.committed,
            fsync_calls: ($inside | where kind == fsync | length),
            fdatasync_calls: ($inside | where kind == fdatasync | length),
            failed: ($inside | where status != 0 | length),
            sync_max_ns: ($elapsed | math max),
            sync_total_ns: ($elapsed | math sum),
            authority_calls_outside_window: (($matching | length) - ($inside | length)),
        }
    } | to json
}
