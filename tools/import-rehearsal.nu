# Disposable QoreDB import rehearsal: pinned metadata and manifest, independent
# inventory, interrupted and resumed verified chunk import, reconciliation,
# backup, separate verification, restore to a fresh path, rechecks and guards.
# Synthetic fixtures are the default. An approved-shaped profile must name an
# existing pinned manifest and explicit signoff; this tool never edits a source
# or builds a real mapping. See docs/import-rehearsal.md.

use ./import-rehearsal-lib.nu *
use ./import-rehearsal-run.nu *
use ./import-rehearsal-source.nu *

const AUTHORIZATION_SCHEMA = "qoredb.import-rehearsal-authorization/v1"
const REHEARSAL_INVENTORY_BYTES = 64 * 1024 * 1024
const GUARD_EXPORT_CAP = 16 * 1024 * 1024

def main [
    --work: path = ""
    --profile: path = "fixtures/import-rehearsal/synthetic-profile.json"
    --fixtures: path = "fixtures/import-rehearsal"
    --signoff: string = ""
    --qoredb: path = "target/release/qoredb"
    --import-plan: path = "target/release/qoredb-import-plan"
    --limit: int = 8
    --show-lines: int = 20
    --deadline-sec: int = 300
    --preflight
] {
    let total_start = (date now)
    require ($work != "") "work_missing" "--work is required and must be a fresh path"
    require ($show_lines > 0 and $deadline_sec > 0) "usage_invalid" "--show-lines and --deadline-sec must be positive"
    if ($work | path exists) { refuse "work_present" $"work area already exists: ($work); use a fresh path" }
    require ($profile | path exists) "profile_missing" $"profile not found: ($profile)"
    require ($qoredb | path exists) "binary_missing" $"qoredb binary not found: ($qoredb)"
    require ($import_plan | path exists) "binary_missing" $"qoredb-import-plan binary not found: ($import_plan)"

    let profile_bytes = (open --raw $profile)
    let profile_json = (try { $profile_bytes | from json } catch {|e| refuse "profile_invalid" $e.msg})
    let limits = ($profile_json | get -o limits | default {})
    let cap_bytes = (($limits | get -o cap_bytes | default 0) | into int)
    let max_transactions = (($limits | get -o max_transactions | default 0) | into int)
    let max_events = (($limits | get -o max_events | default 0) | into int)
    let max_line_bytes = (($limits | get -o max_line_bytes | default 8388608) | into int)
    let source = ($profile_json | get -o source | default {})
    let authorization = ($profile_json | get -o authorization | default {})
    let kind = (($source | get -o kind) | default "")
    require (($profile_json | get -o schema) == "qoredb.import-rehearsal-profile/v1") "profile_schema" "profile schema must be qoredb.import-rehearsal-profile/v1"
    require (($source | get -o format) == "normalized-ndjson") "format_missing" "source.format must be normalized-ndjson before any input is read"
    require ($cap_bytes > 0) "cap_missing" "limits.cap_bytes must be a positive total-input cap"
    require ($max_transactions > 0 and $max_events > 0) "scope_missing" "limits.max_transactions and limits.max_events must bound rehearsal scope"
    require (((($authorization | get -o approval_id) | default "") | str length) > 0) "authorization_missing" "authorization.approval_id is required before any input is read"
    require (((($authorization | get -o kind) | default "") | str length) > 0) "authorization_missing" "authorization.kind is required before any input is read"
    require ($kind in ["synthetic" "approved"]) "source_kind" "source.kind must be synthetic or approved"
    let auth_kind = ($authorization | get -o kind)
    let synthetic_shape = ($kind == "synthetic") or ($auth_kind == "synthetic-approved-shape")
    let signoff_token = (if $signoff == "" { "" } else { (open --raw $signoff | str trim) })
    if $kind == "synthetic" {
        require ($auth_kind == "synthetic-only") "authorization_missing" "synthetic profiles must declare synthetic-only authorization"
    } else {
        require ($auth_kind in ["approved" "synthetic-approved-shape"]) "authorization_missing" "approved-shaped sources need an approved or synthetic-approved-shape authorization record"
        require ($signoff != "") "signoff_missing" "approved-shaped profiles need --signoff matching authorization.approval_id"
        require ($signoff_token == $authorization.approval_id) "signoff_mismatch" "signoff does not match authorization.approval_id"
        require ((($source | get -o path) | default null) != null) "approved_source_missing" "approved-shaped profile must name an existing source directory"
        require ((($source | get -o manifest) | default null) != null) "approved_manifest_missing" "approved-shaped profile must name an existing pinned manifest; this tool does not create a real mapping"
        require ((($source | get -o manifest_sha256) | default null) != null) "manifest_pin_invalid" "approved-shaped profile must pin source.manifest_sha256"
        let approved_source = ($source.path | into string)
        let approved_manifest = ($source.manifest | into string)
        require (($approved_source | path exists) and (($approved_source | path type) == "dir")) "approved_source_missing" $"approved source directory not found: ($approved_source)"
        require ($approved_manifest | path exists) "approved_manifest_missing" $"approved manifest not found: ($approved_manifest)"
        require ((($approved_manifest | path expand | path dirname) == ($approved_source | path expand))) "manifest_binding" "approved manifest must sit in the admitted source directory"
        require (not (path-within ($work | into string) $approved_source)) "path_overlap" "work area must be outside the admitted source"
        require (not (path-within $approved_source ($work | into string))) "path_overlap" "admitted source must be outside the work area"
        require (not (path-within ($profile | into string) $approved_source)) "path_overlap" "approval profile must be outside the admitted source"
        if $signoff != "" {
            require (not (path-within $signoff $approved_source)) "path_overlap" "signoff must be outside the admitted source"
        }
    }
    if $signoff != "" {
        require ($signoff_token == $authorization.approval_id) "signoff_mismatch" "signoff does not match authorization.approval_id"
    }
    let authorization_record = {
        schema: $AUTHORIZATION_SCHEMA
        profile: ($profile | into string)
        profile_sha256: (sha256-file $profile)
        source: $source
        limits: {cap_bytes: $cap_bytes, max_transactions: $max_transactions, max_events: $max_events, max_line_bytes: $max_line_bytes}
        authorization: $authorization
        signoff: (if $signoff == "" { $authorization.approval_id } else { $signoff_token })
        synthetic_only: $synthetic_shape
        deadline_sec: $deadline_sec
        prepared_at: ((date now) | into string)
    }

    # Resolve and lstat the source/manifest before any chunk content is hashed.
    let approved_doc = (if $kind == "approved" { manifest-document ($source.manifest | into string) $source.manifest_sha256 } else { null })
    let chunk_names = (if $kind == "synthetic" { ($source | get -o chunks | default []) } else { $approved_doc.names })
    let namespace = (if $kind == "synthetic" {
        let ns = (($source | get -o namespace) | default "")
        require (($ns | describe) == "string" and $ns != "") "profile_invalid" "synthetic profiles must declare source.namespace"
        $ns
    } else {
        $approved_doc.namespace
    })
    let pre_entries = (if $kind == "synthetic" { fixture-entries ($fixtures | into string) $chunk_names } else { bind-source $approved_doc ($source.path | into string) })
    let total_input = ($pre_entries | get size | math sum)
    require ($total_input <= $cap_bytes) "cap_exceeded" $"total input ($total_input) exceeds cap ($cap_bytes); no chunk content was read"
    require ($total_input <= $REHEARSAL_INVENTORY_BYTES) "rehearsal_scope" $"total input ($total_input) exceeds the fixed 64 MiB inventory bound; this rehearsal never holds a full dataset in memory"
    if $kind == "synthetic" {
        require (not (path-within ($work | into string) ($fixtures | into string))) "path_overlap" "work area must be outside the fixture source"
        require (not (path-within ($fixtures | into string) ($work | into string))) "path_overlap" "fixture source must be outside the work area"
    }
    if $preflight {
        {
            command: "import-rehearsal-preflight"
            authorization: $authorization_record
            source: {kind: $kind, synthetic_shape: $synthetic_shape, dir: (if $kind == "synthetic" { $fixtures | into string } else { $source.path | into string }), manifest_sha256: (if $kind == "approved" { $approved_doc.sha256 } else { null }), chunks: ($pre_entries | length), total_input_bytes: $total_input, inventory_bound_bytes: $REHEARSAL_INVENTORY_BYTES}
            limits: {cap_bytes: $cap_bytes, max_transactions: $max_transactions, max_events: $max_events, show_lines: $show_lines, deadline_sec: $deadline_sec}
        } | to json --raw | print
        exit 0
    }

    # Atomically reserve the fresh work area, then create private subdirectories.
    let reserved = (reserve-private-dir $work)
    if not $reserved.ok { refuse $reserved.class $reserved.detail }
    let evidence = ($work | path join "evidence")
    let cursor_dir = ($work | path join "cursor")
    let negative_dir = ($work | path join "negative")
    for dir in [$evidence $cursor_dir $negative_dir] { mkdir $dir; ^chmod 0700 $dir }
    $authorization_record | to json --raw | save -f ($evidence | path join "authorization.json")

    mut timings = []
    mut checks = []
    let t_export = (date now)
    let export = (if $kind == "synthetic" {
        build-export ($fixtures | into string) $chunk_names ($work | path join "source") $import_plan $namespace $cap_bytes
    } else { null })
    let source_dir_read = (if $kind == "synthetic" { ($work | path join "source") | into string } else { ($source.path | into string | path expand | into string) })
    let manifest_info = (if $kind == "synthetic" { manifest-document $export.manifest null } else { $approved_doc })
    require (($manifest_info.names) == $chunk_names) "manifest_invalid" "manifest chunk order differs from the explicit profile order"
    let manifest_path = (if $kind == "synthetic" { $export.manifest } else { $source.manifest | into string | path expand })
    let manifest_sha = $manifest_info.sha256
    let manifest_bytes = $manifest_info.bytes
    open --raw $manifest_path | save -f ($evidence | path join "manifest.json")
    $timings = ($timings | append {phase: "source-resolve-export", ms: ((((date now) - $t_export) | into int) / 1000000)})

    let t_hash = (date now)
    let bound = (if $kind == "synthetic" { bind-source $manifest_info $source_dir_read } else { $pre_entries })
    let verification = (verify-hashes $bound)
    $verification | to json --raw | save -f ($evidence | path join "chunk-verification.json")
    if $kind == "synthetic" { ^chmod 0555 $source_dir_read }
    let source_identity = ($bound | each {|entry|
        let checked = ($verification | where {|v| $v.file == $entry.file} | first)
        {file: $entry.file, size: $entry.size, mode: $entry.mode, sha256: $checked.actual}
    })
    $source_identity | to json --raw | save -f ($evidence | path join "source-identity-before.json")
    $timings = ($timings | append {phase: "chunk-hash-verification", ms: ((((date now) - $t_hash) | into int) / 1000000)})

    # Read-only structural preflight and independent inventory.
    let t_preflight = (date now)
    let source_checks = ($bound | each {|entry|
        let result = (qcli $qoredb ["source-check" ($entry.path | into string) "--max-bytes" ($entry.size | into string) "--max-line-bytes" ($max_line_bytes | into string) "--request-id-prefix" "rehearsal-check"])
        require ($result.exit == 0) "source_check_failed" $"source-check exited ($result.exit) for ($entry.file)"
        let report = (parse-json $result.stdout "source_check_failed" $"source-check returned invalid JSON for ($entry.file)")
        require ($report.verdict == "shape_valid" and $report.sha256_complete and $report.source.stable and $report.frames.invalid == 0) "source_check_failed" $"source-check refused ($entry.file)"
        require ($report.bytes.read == $report.bytes.source) "source_check_failed" $"source-check read ($report.bytes.read) of ($report.bytes.source) bytes for ($entry.file)"
        {file: $entry.file, report: $report}
    })
    $source_checks | to json --raw | save -f ($evidence | path join "source-checks.json")
    let chunks_text = ($bound | enumerate | each {|e| {index: $e.index, file: $e.item.file, text: (open --raw $e.item.path)}})
    let inventory = (inventory $namespace $chunks_text)
    require ($inventory.counts.transactions <= $max_transactions) "rehearsal_scope" $"($inventory.counts.transactions) transactions exceed max_transactions ($max_transactions)"
    require ($inventory.counts.events <= $max_events) "rehearsal_scope" $"($inventory.counts.events) events exceed max_events ($max_events)"
    require ($limit > 0 and $limit < $inventory.counts.transactions) "limit_invalid" "--limit must interrupt before the final transaction"
    $inventory | to json --raw | save -f ($evidence | path join "expected-inventory.json")
    $timings = ($timings | append {phase: "source-check-and-inventory", ms: ((((date now) - $t_preflight) | into int) / 1000000)})

    # Interrupted start and resumed completion in new private directories.
    let store = ($work | path join "store")
    let t_init = (date now)
    let init = (qcli $qoredb ["init" $store "--cache-bytes" "1048576"])
    require ($init.exit == 0) "init_failed" $"init exited ($init.exit)"
    let initial_info = (parse-json $init.stdout "init_failed" "init returned invalid JSON")
    require ($initial_info.info.head == 0) "init_failed" "fresh store head is not zero"
    $timings = ($timings | append {phase: "init", ms: ((((date now) - $t_init) | into int) / 1000000)})
    let t_start = (date now)
    let start = (qcli $qoredb ["import" $store $manifest_path $cursor_dir "--start" "--limit" ($limit | into string)])
    require ($start.exit == 0) "import_start_failed" $"start import exited ($start.exit)"
    let start_report = (parse-json $start.stdout "import_start_failed" "start import returned invalid JSON")
    $start_report | to json --raw | save -f ($evidence | path join "import-start.json")
    require ($start_report.verdict == "in_progress" and $start_report.limited) "import_start_failed" "start import did not stop at its limit"
    require ($start_report.progress.committed == $limit) "import_start_failed" $"start committed ($start_report.progress.committed), expected ($limit)"
    $timings = ($timings | append {phase: "import-start", ms: ((((date now) - $t_start) | into int) / 1000000)})
    let t_resume = (date now)
    let resume = (qcli $qoredb ["import" $store $manifest_path $cursor_dir])
    require ($resume.exit == 0) "import_resume_failed" $"resumed import exited ($resume.exit)"
    let resume_report = (parse-json $resume.stdout "import_resume_failed" "resumed import returned invalid JSON")
    $resume_report | to json --raw | save -f ($evidence | path join "import-resume.json")
    require ($resume_report.verdict == "complete" and $resume_report.done) "import_resume_failed" "resumed import did not complete"
    require ($resume_report.progress.replayed == 0) "import_resume_failed" "resume replayed transactions instead of continuing"
    require ($resume_report.progress.committed == ($inventory.counts.transactions - $limit)) "import_resume_failed" "resume committed an unexpected count"
    require ($resume_report.progress.first_new_sequence == ($limit + 1)) "import_resume_failed" "resume did not continue the acknowledged sequence"
    require ($resume_report.store_consistent == true) "import_resume_failed" "store did not reconcile after resume"
    require ($resume_report.cursor_persisted.status == "done") "import_resume_failed" "persisted cursor is not done"
    $timings = ($timings | append {phase: "import-resume", ms: ((((date now) - $t_resume) | into int) / 1000000)})

    # Independent logical reconciliation against the pinned inventory.
    let t_observe = (date now)
    let live = (observed-state $qoredb $store $inventory)
    $live | to json --raw | save -f ($evidence | path join "observed-live.json")
    let live_checks = (reconcile $inventory $live)
    $timings = ($timings | append {phase: "observe-live", ms: ((((date now) - $t_observe) | into int) / 1000000)})

    # Verified backup, separate verification, restore to a fresh path.
    let backup_dir = ($work | path join "backup")
    let t_backup = (date now)
    let backup = (qcli $qoredb ["backup" $store $backup_dir])
    require ($backup.exit == 0) "backup_failed" $"backup exited ($backup.exit)"
    let backup_report = (parse-json $backup.stdout "backup_failed" "backup returned invalid JSON")
    $backup_report | to json --raw | save -f ($evidence | path join "backup.json")
    let package_payload = ($backup_dir | path join "store.qdb")
    let package_hash = (sha256-file $package_payload)
    let package_manifest_hash = (sha256-file ($backup_dir | path join "manifest.json"))
    let backup_checks = [
        (expected-check "backup_report_hash" ($backup_report.sha256 == $package_hash) "streamed package payload digest equals the report")
        (expected-check "backup_physical_bytes" (($backup_report.physical_bytes == (stat-file $package_payload).size)) "reported physical bytes equal the payload length")
        (expected-check "backup_store_matches_status" (($backup_report.store.head == $live.status.head) and ($backup_report.store.events == $live.status.events) and ($backup_report.store.logical_payload_bytes == $live.status.logical_payload_bytes)) "package counters equal the live store")
    ]
    $timings = ($timings | append {phase: "backup", ms: ((((date now) - $t_backup) | into int) / 1000000)})
    let t_verify = (date now)
    let verify = (qcli $qoredb ["verify" $backup_dir])
    require ($verify.exit == 0) "verify_failed" $"verify exited ($verify.exit)"
    let verify_report = (parse-json $verify.stdout "verify_failed" "verify returned invalid JSON")
    $verify_report | to json --raw | save -f ($evidence | path join "verify.json")
    require ($verify_report.sha256 == $backup_report.sha256 and $verify_report.physical_bytes == $backup_report.physical_bytes) "verify_failed" "independent verify disagrees with the backup report"
    $timings = ($timings | append {phase: "verify", ms: ((((date now) - $t_verify) | into int) / 1000000)})
    let restore_dir = ($work | path join "restore")
    let t_restore = (date now)
    let restore = (qcli $qoredb ["restore" $backup_dir $restore_dir])
    require ($restore.exit == 0) "restore_failed" $"restore exited ($restore.exit)"
    let restore_report = (parse-json $restore.stdout "restore_failed" "restore returned invalid JSON")
    $restore_report | to json --raw | save -f ($evidence | path join "restore.json")
    let restored = (observed-state $qoredb $restore_dir $inventory)
    $restored | to json --raw | save -f ($evidence | path join "observed-restored.json")
    let restored_checks = (reconcile $inventory $restored)
    let expected_digest = (canonical-digest ($inventory.transactions | each {|t| canonical-transaction $t}))
    let live_digest = (canonical-digest ($live.feed | each {|t| canonical-transaction $t}))
    let restored_digest = (canonical-digest ($restored.feed | each {|t| canonical-transaction $t}))
    let authority_checks = [
        (expected-check "restored_authority_identity" (($restored.status.store_id == $live.status.store_id) and ($restored.status.head == $live.status.head) and ($restored.status.events == $live.status.events) and ($restored.status.logical_payload_bytes == $live.status.logical_payload_bytes)) "restored store identity and counters")
        (expected-check "canonical_feed_agrees" (($expected_digest == $live_digest) and ($live_digest == $restored_digest)) "pinned source, live store and restored store agree")
        (expected-check "verify_store_matches" ($verify_report.store == $backup_report.store) "separate verify re-read the committed store metadata")
        (expected-check "restore_report_matches" (($restore_report.sha256 == $backup_report.sha256) and ($restore_report.store.head == $live.status.head)) "restore report matches package and live head")
        (expected-check "manifest_pinned" (if $kind == "approved" { $manifest_sha == $source.manifest_sha256 } else { $manifest_info.sha256 == $manifest_sha }) "manifest digest pin")
        (expected-check "chunk_hashes_verified" (($verification | all {|v| $v.ok})) "every chunk matched its declared size and SHA-256")
    ]
    $timings = ($timings | append {phase: "restore-and-recheck", ms: ((((date now) - $t_restore) | into int) / 1000000)})

    # Negative guards always use a fresh synthetic fixture export, never owner data.
    let t_guards = (date now)
    mut guard_results = []
    let cursor_guard = (qcli $qoredb ["import" $store $manifest_path $cursor_dir "--start"])
    let cursor_status = (json-or-null (qcli $qoredb ["status" $store]).stdout)
    if $cursor_guard.exit != 1 { refuse "guard_failed" "reusing a populated cursor directory was not refused" }
    let cursor_parsed = (parse-json $cursor_guard.stdout "guard_failed" "cursor guard output invalid")
    if not ($cursor_parsed.verdict == "refused" and $cursor_parsed.error.class == "cursor_present") { refuse "guard_failed" $"cursor guard class was ($cursor_parsed.error.class)" }
    if $cursor_status.head != $live.status.head { refuse "guard_failed" "cursor guard changed the store" }
    $guard_results = ($guard_results | append (expected-check "guard_cursor_present" true "populated cursor refused without changing the store"))

    let fixture_names = (open --raw ($fixtures | path join "order.txt") | lines | where {|line| ($line | str trim) != ""} | each {|line| $line | str trim})
    let guard_template = ($negative_dir | path join "guard-template")
    build-export ($fixtures | into string) $fixture_names $guard_template $import_plan "guard-template" $GUARD_EXPORT_CAP | ignore
    let tampered_source = ($negative_dir | path join "tampered-source")
    ^cp -a $guard_template $tampered_source
    ^chmod 0755 $tampered_source
    let first_guard_chunk = ($tampered_source | path join ($fixture_names | first))
    ^chmod 0644 $first_guard_chunk
    let guard_before = (sha256-file $first_guard_chunk)
    flip-first-byte $first_guard_chunk
    if ((sha256-file $first_guard_chunk) == $guard_before) { refuse "guard_failed" "same-length tamper did not change the chunk digest" }
    let tampered_run = (negative-import $qoredb ($tampered_source | path join "manifest.json") ($negative_dir | path join "store-tampered") ($negative_dir | path join "cursor-tampered") "tampered")
    if not ($tampered_run.exit == 1 and $tampered_run.verdict == "refused" and $tampered_run.class == "chunk_digest_mismatch" and $tampered_run.head == 0) { refuse "guard_failed" $"same-length tampered input was not refused at the chunk digest: ($tampered_run | to json --raw)" }
    $guard_results = ($guard_results | append (expected-check "guard_tampered_input" true "same-length altered chunk refused before any commit"))

    let misplaced_source = ($negative_dir | path join "misplaced-source")
    ^cp -a $guard_template $misplaced_source
    ^chmod 0755 $misplaced_source
    rm ($misplaced_source | path join ($fixture_names | first))
    let misplaced_run = (negative-import $qoredb ($misplaced_source | path join "manifest.json") ($negative_dir | path join "store-misplaced") ($negative_dir | path join "cursor-misplaced") "misplaced")
    if not ($misplaced_run.exit == 1 and $misplaced_run.verdict == "refused" and $misplaced_run.class == "chunk_unreadable" and $misplaced_run.head == 0) { refuse "guard_failed" $"misplaced input was not refused: ($misplaced_run | to json --raw)" }
    $guard_results = ($guard_results | append (expected-check "guard_misplaced_input" true "missing chunk refused before any commit"))

    let tampered_backup = ($negative_dir | path join "tampered-backup")
    ^cp -a $backup_dir $tampered_backup
    ^chmod 0755 $tampered_backup
    ^chmod 0644 ($tampered_backup | path join "store.qdb")
    ^truncate -s -1 ($tampered_backup | path join "store.qdb")
    let tampered_verify = (qcli $qoredb ["verify" $tampered_backup])
    if $tampered_verify.exit != 1 { refuse "guard_failed" "verify accepted a truncated package" }
    $guard_results = ($guard_results | append (expected-check "guard_verify_reads_bytes" true "separate verify refused a truncated package"))

    let mutated_inventory = ($inventory | update bytes {|r| {logical_payload: ($r.bytes.logical_payload + 1)}})
    let mismatch_checks = (reconcile $mutated_inventory $live)
    if (all-ok $mismatch_checks) { refuse "guard_failed" "expected-mismatch control did not fail reconciliation" }
    $guard_results = ($guard_results | append (expected-check "guard_expected_mismatch" true "altered expected inventory fails reconciliation"))

    let bad_variants = [
        {name: "format", class: "format_missing", profile: ($profile_json | update source {|r| $r.source | reject format})}
        {name: "cap", class: "cap_missing", profile: ($profile_json | update limits {|r| $r.limits | reject cap_bytes})}
        {name: "authorization", class: "authorization_missing", profile: ($profile_json | reject authorization)}
    ]
    for variant in $bad_variants {
        let bad_profile = ($negative_dir | path join $"bad-($variant.name).json")
        $variant.profile | to json --raw | save -f $bad_profile
        let bad_work = ($negative_dir | path join $"bad-($variant.name)-work")
        let bad_run = (qcli (which nu | get path | first) [$env.CURRENT_FILE "--preflight" "--work" ($bad_work | into string) "--profile" ($bad_profile | into string) "--qoredb" ($qoredb | into string) "--import-plan" ($import_plan | into string)])
        if $bad_run.exit == 0 or (not ($bad_run.stdout | str contains $'"class":"($variant.class)"')) or ($bad_work | path exists) { refuse "guard_failed" $"profile without ($variant.name) was not refused before work/input creation" }
        $guard_results = ($guard_results | append (expected-check $"guard_authorization_($variant.name)" true $"missing ($variant.name) refused before input read"))
    }

    let existing_work_run = (qcli (which nu | get path | first) [$env.CURRENT_FILE "--preflight" "--work" ($work | into string) "--profile" ($profile | into string) "--qoredb" ($qoredb | into string) "--import-plan" ($import_plan | into string)])
    if $existing_work_run.exit == 0 or (not ($existing_work_run.stdout | str contains '"class":"work_present"')) { refuse "guard_failed" "existing work area was not refused" }
    $guard_results = ($guard_results | append (expected-check "guard_existing_work" true "existing work area refused"))
    $guard_results | to json --raw | save -f ($evidence | path join "guards.json")
    $timings = ($timings | append {phase: "negative-guards", ms: ((((date now) - $t_guards) | into int) / 1000000)})

    # Source integrity after the whole rehearsal and observed sizes.
    let source_after = ($bound | each {|entry|
        let info = (file-metadata $entry.path)
        {file: $entry.file, size: $info.size, mode: $info.mode, sha256: (sha256-file $entry.path)}
    })
    $source_after | to json --raw | save -f ($evidence | path join "source-identity-after.json")
    let source_unchanged = (($source_after | to json --raw) == ($source_identity | to json --raw))
    let manifest_unchanged = ((sha256-file $manifest_path) == $manifest_sha)
    let sizes = {
        source: {bytes: $total_input, chunks: ($chunk_names | length)}
        store: (stat-file ($store | path join "store.qdb"))
        backup: {payload: (stat-file $package_payload), manifest: (stat-file ($backup_dir | path join "manifest.json")), physical_bytes: $backup_report.physical_bytes}
        restore: (stat-file ($restore_dir | path join "store.qdb"))
        cursor: (stat-file ($cursor_dir | path join "cursor.json"))
        logical_payload_bytes: $live.status.logical_payload_bytes
        stored_frame_bytes: $live.status.stored_frame_bytes
        device_io_claimed: false
    }
    $sizes | to json --raw | save -f ($evidence | path join "sizes.json")
    let total_ms = ((((date now) - $total_start) | into int) / 1000000)
    let extra_checks = [
        (expected-check "source_unchanged" $source_unchanged "chunk bytes, sizes and modes unchanged after the rehearsal")
        (expected-check "manifest_unchanged" $manifest_unchanged "manifest digest unchanged")
        (expected-check "deadline" (($total_ms | into int) <= ($deadline_sec * 1000)) $"observed ($total_ms) ms against deadline ($deadline_sec) s")
    ]
    let checks = ($live_checks | append $restored_checks | append $authority_checks | append $backup_checks | append $guard_results | append $extra_checks)
    let passed = (all-ok $checks)
    let summary = {
        command: "import-rehearsal"
        verdict: (if $passed { "pass" } else { "fail" })
        claim: $CLAIM
        profile: {path: ($profile | into string), kind: $kind, synthetic_only: $synthetic_shape, authorization_kind: $auth_kind}
        work: ($work | into string)
        source: {kind: $kind, synthetic_shape: $synthetic_shape, dir: $source_dir_read, chunks: $chunk_names, total_input_bytes: $total_input, manifest: ($manifest_path | into string), manifest_sha256: $manifest_sha, manifest_bytes: $manifest_bytes, pinned_manifest_sha256: (if $kind == "approved" { $source.manifest_sha256 } else { null })}
        limits: {cap_bytes: $cap_bytes, max_transactions: $max_transactions, max_events: $max_events, rehearsal_inventory_bytes: $REHEARSAL_INVENTORY_BYTES, show_lines: $show_lines, deadline_sec: $deadline_sec}
        expected: $inventory.counts
        expected_logical_payload_bytes: $inventory.bytes.logical_payload
        import: {limit: $limit, start: {committed: $start_report.progress.committed, verdict: $start_report.verdict}, resume: {committed: $resume_report.progress.committed, replayed: $resume_report.progress.replayed, verdict: $resume_report.verdict}}
        store: {store_id: $live.status.store_id, head: $live.status.head, events: $live.status.events, logical_payload_bytes: $live.status.logical_payload_bytes, stored_frame_bytes: $live.status.stored_frame_bytes}
        backup: {sha256: $backup_report.sha256, physical_bytes: $backup_report.physical_bytes, verify_sha256: $verify_report.sha256, manifest_sha256: $package_manifest_hash}
        restore: {store_id: $restored.status.store_id, head: $restored.status.head, events: $restored.status.events, logical_payload_bytes: $restored.status.logical_payload_bytes}
        canonical_feed_sha256: {expected: $expected_digest, live: $live_digest, restored: $restored_digest}
        sizes: $sizes
        timings: $timings
        total_ms: $total_ms
        checks: $checks
        checks_passed: ($checks | where ok | length)
        checks_total: ($checks | length)
        evidence: ($evidence | into string)
    }
    $summary | to json --raw | save -f ($evidence | path join "summary.json")
    $checks | to json --raw | save -f ($evidence | path join "checks.json")
    let failures = ($checks | where {|c| not $c.ok} | each {|c| $"- FAIL ($c.name): ($c.detail)"})
    let preview = ($live.feed | first $show_lines | each {|t| $"- transaction ($t.sequence) ($t.request_id) events=(($t.events | length))"})
    let body = ([
        $"Profile: ($kind); synthetic shape: ($synthetic_shape); work: ($work); evidence: ($evidence)"
        ""
        $"Source: ($source_dir_read); ($total_input) bytes in ($chunk_names | length) chunks; manifest sha256 ($manifest_sha)."
        ""
        $"Expected: ($inventory.counts.transactions) transactions, ($inventory.counts.events) events, ($inventory.bytes.logical_payload) logical payload bytes."
        ""
        $"Imported: head ($live.status.head), events ($live.status.events), logical ($live.status.logical_payload_bytes), stored frames ($live.status.stored_frame_bytes)."
        ""
        $"Backup: ($backup_report.physical_bytes) physical bytes, sha256 ($backup_report.sha256); verify agreed; restore head ($restored.status.head)."
        ""
        $"Canonical feed: expected ($summary.canonical_feed_sha256.expected), live ($live_digest), restored ($restored_digest)."
        ""
        $"Checks: ($summary.checks_passed)/($summary.checks_total) passed; total ($total_ms) ms against ($deadline_sec) s deadline."
        ""
    ] | append (if ($failures | is-empty) { [] } else { ["## Failures" ""] | append $failures | append [""] }) | append [
        $"## Evidence preview — show cap ($show_lines)"
        ""
    ] | append $preview | str join (char nl)) + (char nl)
    ([$"# Import rehearsal — ($summary.verdict)" ""] | append [$body] | str join (char nl)) | save -f ($evidence | path join "rehearsal.md")
    $summary | to json --raw | print
    if not $passed { exit 1 }
}
