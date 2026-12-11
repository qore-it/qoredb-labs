# Fixture, approved-shaped, rejection and deadline tests for the import rehearsal.
# Run from the repository root: nu tools/import-rehearsal-tests.nu

use ./import-rehearsal-lib.nu *
use ./import-rehearsal-run.nu [read-envelope read-audit]
use ./import-rehearsal-source.nu *
use std assert

const FIXTURES = "fixtures/import-rehearsal"
const REHEARSAL = "tools/import-rehearsal.nu"
const BOUNDED = "tools/import-rehearsal-bounded.nu"
const QOREDB = "target/release/qoredb"
const PLAN = "target/release/qoredb-import-plan"
const TOKEN = "synthetic-approved-shape-no-user-data"

def fixture-inventory [] {
    let chunks = (ls $"($FIXTURES)/part-*.ndjson" | sort-by name | enumerate | each {|e|
        {index: $e.index, file: ($e.item.name | path basename), text: (open --raw $e.item.name)}
    })
    inventory "rehearsal-001" $chunks
}

def run-bounded [work: path, profile: path, signoff: string, deadline: int] {
    let nu_bin = (which nu | get path | first)
    let args = ["--work" ($work | into string) "--profile" ($profile | into string) "--deadline-sec" ($deadline | into string) "--show-lines" "5" "--qoredb" $QOREDB "--import-plan" $PLAN]
    let full = if $signoff == "" { $args } else { $args | append ["--signoff" $signoff] }
    run-external $nu_bin $BOUNDED ...$full | complete
}

def refusal-class [result: record] {
    try { ($result.stdout | from json).error.class } catch { "no-json" }
}

def approved-profile [base: path, source: path, manifest: path, manifest_sha: string, namespace: string] {
    let profile = {
        schema: "qoredb.import-rehearsal-profile/v1"
        source: {kind: "approved", format: "normalized-ndjson", path: ($source | into string), manifest: ($manifest | into string), manifest_sha256: $manifest_sha, namespace: $namespace, chunks: ["part-00001.ndjson", "part-00002.ndjson", "part-00003.ndjson"]}
        limits: {cap_bytes: 1048576, max_transactions: 64, max_events: 128, max_line_bytes: 8388608}
        authorization: {kind: "synthetic-approved-shape", approval_id: $TOKEN, approved_by: "repo-fixtures", record: "Explicitly synthetic approved-shaped rehearsal. No owner export or real authorization."}
    }
    $profile | to json --raw | save -f ($base | path join "profile.json")
    $TOKEN | save -f ($base | path join "signoff.txt")
    {profile: ($base | path join "profile.json"), signoff: ($base | path join "signoff.txt")}
}

def make-approved-export [base: path, namespace: string] {
    let export = (build-export $FIXTURES ["part-00001.ndjson" "part-00002.ndjson" "part-00003.ndjson"] ($base | path join "source") $PLAN $namespace 1048576)
    ^chmod 0555 ($base | path join "source")
    $export
}

def main [] {
    assert (($QOREDB | path exists) and ($PLAN | path exists)) "build release binaries first: cargo build --release -p qoredb-cli --bin qoredb --bin qoredb-import-plan"
    assert (($BOUNDED | path exists)) "bounded launcher missing"
    let inv = (fixture-inventory)
    assert ($inv.counts.transactions == 16) "transactions"
    assert ($inv.counts.events == 22) "events"
    assert ($inv.counts.entities == 10) "entities"
    assert ($inv.counts.puts == 15) "puts"
    assert ($inv.counts.deletes == 5) "deletes"
    assert ($inv.counts.restores == 2) "restores"
    assert ($inv.counts.multi_mutation_transactions == 4) "multi-mutation transactions"
    assert ($inv.counts.blank_lines == 1) "blank lines"
    assert ($inv.counts.generated_ids == 1) "generated IDs"
    assert ($inv.counts.explicit_ids == 15) "explicit IDs"
    assert ($inv.counts.physical_lines == 17) "physical lines"
    assert ($inv.bytes.logical_payload == 237) "logical payload bytes"
    assert ((($inv.transactions | get request_id) | get 4) == "rehearsal-001/0/5") "generated ID for chunk 0 physical line 5"
    assert ((($inv.transactions | get request_id) | any {|id| $id == "rehearsal/0005"}) == false) "no explicit ID replaces the generated one"

    let o2 = ($inv.entities | get -o "orders/002")
    assert (($o2 | length) == 4) "orders/002 version count"
    assert ($o2.1.operation.kind == "delete" and $o2.1.prior_live == {transaction: 2, ordinal: 0}) "tombstone prior_live"
    assert ($o2.2.operation.kind == "restore" and $o2.2.predecessor == {transaction: 5, ordinal: 0}) "restore predecessor"
    assert ($o2.3.operation.payload == "order-002:v2") "final live payload"
    let o1 = ($inv.entities | get -o "orders/001")
    assert (($o1 | length) == 6) "orders/001 intra-history depth"
    assert ($o1.4.operation.kind == "delete" and $o1.4.prior_live == {transaction: 12, ordinal: 0}) "intra-history tombstone references the prior live version"
    assert ($o1.5.operation.kind == "restore" and $o1.5.predecessor == {transaction: 13, ordinal: 0}) "intra-history restore predecessor"
    assert (($inv.entities | get -o "orders/004").1.id == {transaction: 10, ordinal: 2}) "multi-mutation ordinal"
    assert (($inv.live | get entity) == ["invoices/001" "orders/001" "orders/002" "orders/006" "orders/007" "orders/008" "orders/009"]) "live keys"

    let late = (event-time-expected ($inv.entities | get -o "orders/007") 700)
    assert ($late.id == {transaction: 11, ordinal: 0}) "late event point at its effective time"
    assert ((event-time-expected ($inv.entities | get -o "orders/007") 650) == null) "no version before the first effective time"
    assert ((event-time-expected ($inv.entities | get -o "invoices/001") 949).operation.payload == "invoice-001:alpha") "effective-time tie-free lookup"

    let canonical = (canonical-digest ($inv.transactions | each {|t| canonical-transaction $t}))
    assert ($canonical == "fbc32e441cdd9a8a26b21d9abe5f3e2ee507217382f7d0dce55c8606bd926178") "pinned fixture canonical digest"
    let reordered = {sequence: 1, request_id: "x", events: [{id: {ordinal: 0, transaction: 1}, entity: "e", event_time: null, predecessor: null, prior_live: null, operation: {payload: "p", kind: "put"}}]}
    let normalised = (canonical-transaction {sequence: 1, request_id: "x", events: [{id: {transaction: 1, ordinal: 0}, entity: "e", event_time: null, predecessor: null, prior_live: null, operation: {kind: "put", payload: "p"}}]})
    assert ((canonical-digest [(canonical-transaction $reordered)]) == (canonical-digest [(canonical-transaction $normalised)])) "canonical digest is independent of record key order"

    let tmp = ((^mktemp -d /tmp/opencode/qoredb-import-rehearsal-tests.XXXXXX) | str trim)
    let base_profile = (open --raw ($FIXTURES | path join "synthetic-profile.json") | from json)
    let no_format = ($base_profile | update source {|r| $r.source | reject format})
    let no_cap = ($base_profile | update limits {|r| $r.limits | reject cap_bytes})
    let no_auth = ($base_profile | reject authorization)
    for case in [
        {name: "format", class: "format_missing", document: $no_format}
        {name: "cap", class: "cap_missing", document: $no_cap}
        {name: "authorization", class: "authorization_missing", document: $no_auth}
    ] {
        let profile = ($tmp | path join $"bad-($case.name).json")
        $case.document | to json --raw | save -f $profile
        let run = (run-bounded ($tmp | path join $"bad-work-($case.name)") $profile "" 60)
        assert ($run.exit_code == 1) $"missing ($case.name): exit ($run.exit_code)"
        assert ((refusal-class $run) == $case.class) $"missing ($case.name): class (refusal-class $run)"
        assert (not (($tmp | path join $"bad-work-($case.name)") | path exists)) $"missing ($case.name): work area created"
    }

    let no_signoff = ($base_profile
        | update source {|r| $r.source | update kind "approved" | update path ($FIXTURES | path join "missing") | update manifest ($FIXTURES | path join "manifest.json")}
        | update authorization {|r| $r.authorization | update kind "approved"})
    let signoff_profile = ($tmp | path join "signoff-missing.json")
    $no_signoff | to json --raw | save -f $signoff_profile
    let no_signoff_run = (run-bounded ($tmp | path join "work-no-signoff") $signoff_profile "" 60)
    assert ((refusal-class $no_signoff_run) == "signoff_missing") "approved-shaped profile without signoff"

    let existing = ($tmp | path join "existing")
    mkdir ($existing | path join "evidence")
    let marker = ($existing | path join "evidence" "bounded.out")
    "do not change" | save $marker
    let existing_run = (run-bounded $existing ($FIXTURES | path join "synthetic-profile.json") "" 60)
    assert ((refusal-class $existing_run) == "work_present") "existing work area refusal"
    assert ((open --raw $marker) == "do not change") "existing work evidence preserved"

    let reserved_work = ($tmp | path join "reserved")
    let reserved_logs = $"($reserved_work).bounded-logs"
    mkdir $reserved_logs
    let reserved_marker = ($reserved_logs | path join "stdout.log")
    "previous log" | save $reserved_marker
    let reserved_run = (run-bounded $reserved_work ($FIXTURES | path join "synthetic-profile.json") "" 60)
    assert ((refusal-class $reserved_run) == "log_reservation_failed") "old log directory refusal"
    assert ((open --raw $reserved_marker) == "previous log") "existing log preserved"
    assert (not ($reserved_work | path exists)) "log refusal did not create a work area"

    let no_work = (run-external (which nu | get path | first) $REHEARSAL "--preflight" "--profile" $"($FIXTURES)/synthetic-profile.json" "--qoredb" $QOREDB "--import-plan" $PLAN | complete)
    assert (($no_work.exit_code == 1) and ($no_work.stdout | str contains '"class":"work_missing"')) "missing work path refusal"

    # Finalized synthetic default end-to-end run.
    let synthetic_work = ($tmp | path join "synthetic-work")
    let synthetic_run = (run-bounded $synthetic_work ($FIXTURES | path join "synthetic-profile.json") "" 120)
    assert (($synthetic_run.exit_code == 0)) $"synthetic rehearsal failed: ($synthetic_run.stderr)"
    let synthetic = ($synthetic_run.stdout | from json)
    assert (($synthetic.verdict == "pass") and ($synthetic.checks_passed == $synthetic.checks_total)) "synthetic checks"
    assert ($synthetic.source.kind == "synthetic" and $synthetic.source.synthetic_shape) "synthetic source shape"
    assert (($synthetic.source.dir | path basename) == "source") "synthetic source dir under work"
    assert ($synthetic.store.head == 16 and $synthetic.store.events == 22 and $synthetic.store.logical_payload_bytes == 237) "synthetic retained counts"
    assert ($synthetic.canonical_feed_sha256.expected == $synthetic.canonical_feed_sha256.live and $synthetic.canonical_feed_sha256.live == $synthetic.canonical_feed_sha256.restored) "synthetic canonical feed"

    let store = ($synthetic_work | path join "store")
    let feed = (read-envelope $QOREDB ["feed" $store "--rows" "3"])
    assert ($feed.pages > 1 and ($feed.items | get sequence) == ($inv.transactions | get sequence)) "feed across sequence cursors"
    let history = (read-envelope $QOREDB ["history" $store "orders/001" "--rows" "2"])
    assert ($history.pages > 1 and $history.items == $o1) "history across sequence cursors"
    let range = (read-envelope $QOREDB ["range" $store "--rows" "2"])
    assert ($range.pages > 1 and $range.items == $inv.live) "range across raw key cursors"
    let audit = (read-audit $QOREDB $store 3)
    assert ($audit.pages > 1 and $audit.transactions == 16 and $audit.events == 22 and $audit.logical_payload_bytes == 237 and $audit.cut == 16) "audit across sequence cursors"

    # Finalized approved-shaped end-to-end run over a fresh copied synthetic export.
    let approved_base = ($tmp | path join "approved-base")
    ^mkdir -m 0700 $approved_base
    let approved_export = (make-approved-export $approved_base "rehearsal-approved-test")
    let approved = (approved-profile $approved_base ($approved_base | path join "source") $approved_export.manifest $approved_export.sha256 "rehearsal-approved-test")
    let approved_run = (run-bounded ($approved_base | path join "work") $approved.profile ($approved.signoff | into string) 120)
    assert (($approved_run.exit_code == 0)) $"approved-shaped rehearsal failed: ($approved_run.stderr)"
    let approved_summary = ($approved_run.stdout | from json)
    assert (($approved_summary.verdict == "pass") and ($approved_summary.checks_passed == $approved_summary.checks_total)) "approved-shaped checks"
    assert ($approved_summary.profile.kind == "approved" and $approved_summary.profile.synthetic_only) "approved-shaped is explicitly synthetic"
    assert (($approved_summary.source.dir | path expand) == ($approved_base | path join "source" | path expand)) "approved summary.source.dir is the admitted export"
    assert ($approved_summary.source.pinned_manifest_sha256 == $approved_export.sha256) "approved pinned manifest digest"
    assert (($approved_summary.expected.transactions == 16) and ($approved_summary.store.logical_payload_bytes == 237)) "approved-shaped retained counts"
    assert (($approved_summary.canonical_feed_sha256.expected == $approved_summary.canonical_feed_sha256.live) and ($approved_summary.canonical_feed_sha256.live == $approved_summary.canonical_feed_sha256.restored)) "approved-shaped canonical feed"
    let unchanged = (open ($approved_summary.evidence | path join "source-identity-before.json"))
    let unchanged_after = (open ($approved_summary.evidence | path join "source-identity-after.json"))
    assert (($unchanged | to json --raw) == ($unchanged_after | to json --raw)) "approved read-only source identity unchanged"

    # Malicious chunk path: rejected before a work area or chunk content read.
    let mal_path = ($tmp | path join "mal-path")
    ^mkdir -m 0700 $mal_path
    ^mkdir -m 0700 ($mal_path | path join "source")
    cp ($FIXTURES | path join "part-00001.ndjson") ($mal_path | path join "source" "part-00001.ndjson")
    let mal_doc = {schema: "qoredb.import/v1", namespace: "mal-1", chunks: [{file: "../escape.ndjson", bytes: 995, sha256: "4734aa3e304c7a74dca26219b2d3df12d6498becd554f9d80e9af89b95c7f9b2"}]}
    $mal_doc | to json --raw | save -f ($mal_path | path join "source" "manifest.json")
    let mal_sha = (sha256-file ($mal_path | path join "source" "manifest.json"))
    let mal = (approved-profile $mal_path ($mal_path | path join "source") ($mal_path | path join "source" "manifest.json") $mal_sha "mal-1")
    let mal_run = (run-bounded ($mal_path | path join "work") $mal.profile ($mal.signoff | into string) 60)
    assert ((refusal-class $mal_run) == "chunk_path_invalid") "path traversal refusal"
    assert (not (($mal_path | path join "work") | path exists)) "path traversal created a work area"

    # Symlink chunk: lstat refusal before hashing; target is unreadable so any open would fail.
    let mal_link = ($tmp | path join "mal-link")
    ^mkdir -m 0700 $mal_link
    ^mkdir -m 0700 ($mal_link | path join "source")
    "secret\n" | save -f ($mal_link | path join "source" "secret.ndjson")
    ^chmod 000 ($mal_link | path join "source" "secret.ndjson")
    ^ln -s secret.ndjson ($mal_link | path join "source" "evil.ndjson")
    let link_doc = {schema: "qoredb.import/v1", namespace: "mal-link", chunks: [{file: "evil.ndjson", bytes: 7, sha256: "0000000000000000000000000000000000000000000000000000000000000000"}]}
    $link_doc | to json --raw | save -f ($mal_link | path join "source" "manifest.json")
    let link_sha = (sha256-file ($mal_link | path join "source" "manifest.json"))
    let link = (approved-profile $mal_link ($mal_link | path join "source") ($mal_link | path join "source" "manifest.json") $link_sha "mal-link")
    let link_run = (run-bounded ($mal_link | path join "work") $link.profile ($link.signoff | into string) 60)
    assert ((refusal-class $link_run) == "chunk_not_regular") "symlink refusal"
    assert (not (($mal_link | path join "work") | path exists)) "symlink refusal created a work area"

    # Same-length digest mismatch: refused before source-check/inventory/import.
    let mal_digest = ($tmp | path join "mal-digest")
    ^mkdir -m 0700 $mal_digest
    let digest_export = (make-approved-export $mal_digest "mal-digest-1")
    let first = ($digest_export.dir | path join "part-00001.ndjson")
    ^chmod 0644 $first
    flip-first-byte $first
    let digest = (approved-profile $mal_digest $digest_export.dir $digest_export.manifest $digest_export.sha256 "mal-digest-1")
    let digest_run = (run-bounded ($mal_digest | path join "work") $digest.profile ($digest.signoff | into string) 60)
    assert ((refusal-class $digest_run) == "chunk_digest_mismatch") "digest mismatch refusal"
    assert (not (($mal_digest | path join "work" "evidence" "source-checks.json") | path exists)) "digest refusal did not run source-check"
    assert (not (($mal_digest | path join "work" "store") | path exists)) "digest refusal did not create a store"

    # Deadline enforcement: GNU timeout kills a run that exceeds the whole-process bound.
    let timeout_work = ($tmp | path join "timeout-work")
    let timeout_run = (run-bounded $timeout_work ($FIXTURES | path join "synthetic-profile.json") "" 1)
    assert (($timeout_run.exit_code == 1) and ((refusal-class $timeout_run) == "deadline_exceeded")) "deadline enforcement"
    assert ((($"($timeout_work).bounded-logs" | path join "stdout.log") | path exists)) "deadline refusal preserved child stdout log"

    ^chmod -R u+w $tmp
    rm -r $tmp
    print "import-rehearsal tests: ok"
}
