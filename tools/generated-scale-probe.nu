# One bounded scale-ladder cell. Run under GNU timeout from the repo root.

use ./import-rehearsal-lib.nu [generated-id canonical-digest]
use ./import-rehearsal-run.nu [qcli require refuse parse-json read-audit stat-file reserve-private-dir]
use ./import-rehearsal-source.nu [manifest-document sha256-file]

const QOREDB = "target/release/qoredb"
const PLAN = "target/release/qoredb-import-plan"
const NAMESPACE = "generated-sizing-001"
const ROWS = 192
const CUT = 220
const BYTE_CAP = 520 * 1024 * 1024

def byte-cap [scale: int] {
    require ($scale in [1 4 16 32]) "scale_invalid" "--scale must be 1, 4, 16 or 32"
    if $scale == 32 { 2 * $BYTE_CAP } else { $BYTE_CAP }
}

def cli-json [bin: path, args: list<any>, receipt: path] {
    let result = (qcli $bin $args)
    $result.stdout | save $receipt
    $result.stderr | save $"($receipt).stderr"
    require ($result.exit == 0) "scale_command_failed" $"($args.0) exit ($result.exit); see ($receipt)"
    parse-json $result.stdout "scale_json" $"invalid report in ($receipt)"
}

def intent [row: record] {
    let op = $row.operation
    let body = if $op.kind == "delete" {
        {kind: $op.kind, reason: $op.reason}
    } else {
        {kind: $op.kind, payload: $op.payload}
    }
    {entity: $row.entity, event_time: ($row | get -o event_time), operation: $body}
}

def feed-check [source: path, store: path, spec: record, head: int] {
    $spec.chunks | enumerate | each {|chunk|
        let offset = $chunk.index * $ROWS
        let end = $offset + $ROWS
        let path = ($source | path join $chunk.item.file)
        let expected = (open --raw $path | lines | enumerate
            | where {|line| $line.item != ""}
            | enumerate | each {|r|
                let doc = ($r.item.item | from json)
                let id = ($doc | get -o request_id)
                let request = if $id == null { generated-id $NAMESPACE $chunk.index ($r.item.index + 1) } else { $id }
                {sequence: ($offset + $r.index + 1), request_id: $request, events: ($doc.mutations | each {|m| intent $m})}
            })
        let result = (qcli $QOREDB ["feed" $store "--at" ($head | into string) $"--after=($offset)" "--rows" ($ROWS | into string) "--bytes" "33554432" "--envelope"])
        require ($result.exit == 0) "scale_feed" $"feed failed at offset ($offset)"
        let page = (parse-json $result.stdout "scale_feed" "invalid feed page")
        let next = if $end == $head { null } else { $end }
        require ($page.next == $next and ($expected | length) == $ROWS) "scale_feed" $"unexpected chunk or page boundary at offset ($offset)"
        let actual = ($page.items | each {|t|
            {sequence: $t.sequence, request_id: $t.request_id, events: ($t.events | each {|m| intent $m})}
        })
        let source_sha = (canonical-digest $expected)
        let feed_sha = (canonical-digest $actual)
        require ($source_sha == $feed_sha) "scale_feed" $"source and feed differ for chunk ($chunk.item.file)"
        {file: $chunk.item.file, first: ($offset + 1), last: $end, source_sha256: $source_sha, feed_sha256: $feed_sha}
    }
}

def main [--work: path, --scale: int] {
    let cap = (byte-cap $scale)
    require ($work != "") "work_missing" "--work must name a fresh directory"
    let reserved = (reserve-private-dir $work)
    if not $reserved.ok { refuse $reserved.class $reserved.detail }
    let source = ($work | path join "export")
    let store = ($work | path join "store")
    let cursor = ($work | path join "cursor")
    let generator = (which rust-script | get path | first)
    let generated = (qcli $generator ["tools/generated-import-slice.rs" $source ($scale | into string)])
    require ($generated.exit == 0) "scale_generate" $generated.stderr
    let manifest = ($source | path join "manifest.json")
    cli-json $PLAN [$source ($source | path join "order.txt") $NAMESPACE "--max-bytes" ($cap | into string)] $manifest | ignore
    let spec = (manifest-document $manifest null)
    require (($spec.chunks | length) == (3 * $scale) and $spec.total_bytes <= $cap) "scale_source" "unexpected generated source size"
    let chunk_paths = ($spec.names | each {|name| $source | path join $name})
    ^chmod 0444 $manifest ($source | path join "order.txt") ...$chunk_paths
    ^chmod 0555 $source

    let init = (cli-json $QOREDB ["init" $store "--cache-bytes" "1048576"] ($work | path join "init.json"))
    require ($init.info.head == 0) "scale_store" "starting store is not empty"
    let start = (cli-json $QOREDB ["import" $store $manifest $cursor "--start" "--limit" ($CUT | into string)] ($work | path join "start.json"))
    require ($start.progress.committed == $CUT and $start.verdict == "in_progress") "scale_start" "import did not acknowledge the planned interruption"
    cli-json $QOREDB ["import" $store $manifest $cursor] ($work | path join "resume.json") | ignore
    cli-json $QOREDB ["status" $store] ($work | path join "status.json") | ignore
    summarize $work $scale
}

export def summarize [work: path, scale: int] {
    let cap = (byte-cap $scale)
    let n = 576 * $scale
    let events = 618 * $scale
    let retained = 32102400 * $scale
    let source = ($work | path join "export")
    let store = ($work | path join "store")
    let manifest = ($source | path join "manifest.json")
    let spec = (manifest-document $manifest null)
    require ($spec.namespace == $NAMESPACE and ($spec.chunks | length) == (3 * $scale) and $spec.total_bytes <= $cap) "scale_source" "unexpected generated source"
    let start = (open ($work | path join "start.json"))
    let resume = (open ($work | path join "resume.json"))
    require ($start.progress.committed == $CUT and $start.verdict == "in_progress" and $start.cursor.manifest_sha256 == $spec.sha256) "scale_start" "interruption receipt does not match the manifest"
    require ($resume.progress.committed == ($n - $CUT) and $resume.progress.replayed == 0 and $resume.verdict == "complete" and $resume.store_consistent and $resume.cursor_persisted.status == "done" and $resume.cursor.manifest_sha256 == $spec.sha256 and $resume.cursor.store_id == $start.cursor.store_id) "scale_resume" "import did not reconcile resumed commits"
    let status = (open ($work | path join "status.json"))
    require ($status.head == $n and $status.events == $events and $status.logical_payload_bytes == $retained and $status.recovery_mode == "scan") "scale_store" "store counts or recovery mode differ from the frozen profile"
    let verify_started = (date now)
    let chunks = (feed-check $source $store $spec $n)
    let audit = (read-audit $QOREDB $store)
    require ($audit.transactions == $n and $audit.events == $events and $audit.logical_payload_bytes == $retained and $audit.cut == $n) "scale_audit" "audit totals disagree with the generator"
    require ((sha256-file $manifest) == $spec.sha256) "scale_manifest" "manifest changed during the cell"
    require ($start.elapsed_ms > 0 and $resume.elapsed_ms > 0) "scale_clock" "non-positive import duration"
    $chunks | to json | save ($work | path join "feed-chunks.json")
    let verify_ms = (((date now) - $verify_started) | into int) / 1000000
    {
        schema: "qoredb/generated-scale-cell/v1",
        qualification_evidence: false,
        scale: $scale,
        manifest_sha256: $spec.sha256,
        input_bytes: $spec.total_bytes,
        transactions: $n,
        events: $events,
        logical_payload_bytes: $retained,
        stored_frame_bytes: $status.stored_frame_bytes,
        store_bytes: (stat-file ($store | path join "store.qdb")),
        audit: $audit,
        checked_chunks: ($chunks | length),
        import_start_ms: $start.elapsed_ms,
        import_resume_ms: $resume.elapsed_ms,
        verify_ms: $verify_ms,
    } | to json | tee { save ($work | path join "summary.json") } | print
}
