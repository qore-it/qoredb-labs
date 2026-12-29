//! QoreDB operator CLI.

use std::ffi::OsString;
use std::fmt;
use std::io::Write;

mod args;
mod branch;
mod code_options;
mod commands;
mod import;
mod ingest;
mod output;
mod range;
mod reads;
mod release_audit;
mod repair_code;
mod repair_pool;
mod repair_tier;
mod screen;
mod search;
mod service;
mod session;
mod subscription;
mod transaction;

pub struct Failure {
    pub message: String,
    pub code: i32,
}

impl Failure {
    pub fn new(message: impl Into<String>) -> Self {
        Failure {
            message: message.into(),
            code: 1,
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Failure {
            message: message.into(),
            code: 2,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl fmt::Debug for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

pub type Result<T> = std::result::Result<T, Failure>;

pub(crate) fn fail<E: fmt::Display>(error: E) -> Failure {
    Failure::new(error.to_string())
}

pub fn main() -> i32 {
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    run(std::env::args_os().skip(1), &mut out, &mut err)
}

pub fn run<I>(argv: I, out: &mut dyn Write, err: &mut dyn Write) -> i32
where
    I: IntoIterator<Item = OsString>,
{
    let argv = argv
        .into_iter()
        .map(|argument| argument.to_string_lossy().into_owned());
    match dispatch(argv, out, err) {
        Ok(()) => 0,
        Err(failure) => {
            let _ = writeln!(err, "error: {}", failure.message);
            let _ = err.flush();
            failure.code
        }
    }
}

fn dispatch<I>(argv: I, out: &mut dyn Write, err: &mut dyn Write) -> Result<()>
where
    I: IntoIterator<Item = String>,
{
    let args = args::Args::parse(argv)?;
    if args.has("version") {
        writeln!(out, "qoredb {}", env!("CARGO_PKG_VERSION"))
            .map_err(|error| Failure::new(error.to_string()))?;
        return Ok(());
    }
    let command = match args.command.as_deref() {
        Some("help") => {
            print_help(out, args.optional_arg(0))?;
            return Ok(());
        }
        Some(command) => command,
        None => {
            print_help(out, None)?;
            return Ok(());
        }
    };
    if args.help_requested() {
        print_help(out, Some(command))?;
        return Ok(());
    }
    match command {
        "serve" => service::serve(&args, out),
        "request" => service::request(&args, out),
        "session" => session::run(&args, out),
        "stop" => service::stop(&args, out),
        "init" => commands::init(&args, out, err),
        "status" => commands::status(&args, out, err),
        "recover" => commands::recover(&args, out, err),
        "repair-tier" => repair_tier::run(&args, out),
        "repair-pool" => repair_pool::run(&args, out),
        "repair-code" => repair_code::run(&args, out),
        "pin" => reads::pin(&args, out, err),
        "point" => reads::point(&args, out, err),
        "history" => reads::history(&args, out, err),
        "feed" => reads::feed(&args, out, err),
        "range" => range::run(&args, out, err),
        "audit" => reads::audit(&args, out, err),
        "release-audit" => release_audit::run(&args, out, err),
        "fork" => branch::fork(&args, out, err),
        "branches" => branch::branches(&args, out, err),
        "subscribe" => subscription::subscribe(&args, out, err),
        "subscription" => subscription::subscription(&args, out, err),
        "poll" => subscription::poll(&args, out, err),
        "ack" => subscription::ack(&args, out, err),
        "index" => search::index(&args, out, err),
        "search" => search::search(&args, out, err),
        "ingest" => ingest::run(&args, out, err),
        "transact" => transaction::transact(&args, out, err),
        "outcome" => transaction::outcome(&args, out, err),
        "import" => import::run(&args, out, err),
        "source-check" => ingest::check_source(&args, out, err),
        "backup" => commands::backup(&args, out, err),
        "verify" => commands::verify(&args, out, err),
        "restore" => commands::restore(&args, out, err),
        "screen" => screen::run(&args, out, err),
        other => Err(Failure::usage(format!(
            "unknown command {other:?}; run qoredb help"
        ))),
    }
}

fn print_help(out: &mut dyn Write, command: Option<&str>) -> Result<()> {
    let text = match command {
        Some("serve") => {
            concat!(
                "usage: qoredb serve ROOT --socket PATH [--max-clients N] [--idle-ms N] [--cache-bytes N] [--serial] [--group-size N] [--maintenance off|auto|eager] [--maintenance-rows N] [--maintenance-ms N] [--partition-rows N [--hot-rows N] [--partition-ms N]] [--compact-frames [--frame-packing independent|temporal|planned|adaptive]] [--no-trim] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR] [--code-placement digest|cycle|balanced|online|window] [--code-extent-ranges N] [--tier-ms N | --tier-paused] [--code-scrub-ms N [--code-scrub-batch N] [--code-scrub-lanes N] [--reflink-repair]] [--tier-read whole|frame|auto [--tier-cache-bytes N] [--share-proofs]] [--mirror-dir DIR [--mirror-ms N] [--mirror-max-bytes N]]\n\n",
                "--reflink-repair requires --code-scrub-ms and grouped coded extents. Attempt copy-on-write replacement of damaged pieces, never in-place writes. Verify the entire file. Readiness adds reflink_repair:true and code_scrub adds reflink counters to work and return_work for this bind only. See repair-code --help for fallback rules.\n\n",
                "Graceful shutdown can reclaim free catalog pages in small scan-mode stores (256 KiB to 8 MiB), at the cost of extra close time and syncs. --no-trim skips this work. It is independent of sealed codecs and external objects.\n\n",
                "Serve one existing store over a same-user Unix socket in a private directory. --group-size 1..=8 shares publication across waiting main commits (default 1). --serial also locks reads. Use qoredb stop for graceful shutdown.\n\n",
                "--maintenance defaults to off. Auto resumes unfinished main indexes and starts text indexing on selective demand; eager starts immediately. --maintenance-rows is 1..=16 transactions per batch (default 8, at most 8 MiB of frames); --maintenance-ms is 1..=60000 between batches (default 25). These flags require auto or eager.\n\n",
                "--partition-rows 1..=256 enables automatic sealing of older main frames in this file (default off). The first move upgrades the layout; older binaries cannot open it. Back up first. --hot-rows protects 0..=1000000 newest positions (default 128). --partition-ms is 1..=60000 between moves (default 25).\n\n",
                "--compact-frames requires an explicit --partition-rows and works with local, --tier-dir, --tier-pool and --tier-code data. During sealing, it verifies and stores a smaller binary transaction as codec 2, otherwise it keeps the existing frame. The first compact range changes the layout; older operators refuse the store even for backup, so back up first. The {\"op\":\"compaction\"} request reports enabled per bind, durable compact_layout, sealed batches and transactions, compacted and preserved frames, and input/output/saved envelope bytes for newly sealed ranges only.\n\n",
                "--frame-packing independent|temporal|planned|adaptive requires both --compact-frames and --partition-rows. Omit it to disable packing; there is no 'off' spelling. The first packed frame makes an irreversible format change for operators predating packing: back up first. All modes verify installed frames against the canonical transaction.\n",
                "  independent: try a Zstd-compressed compact body (codec 3). Keep it only if strictly shorter than the compact or original winner.\n",
                "  temporal: take the first eligible reference (codec 4). Only single puts of the same key in one range can reference their immediate independent predecessor. No chains. Both canonical lengths must be at most 32768 bytes, the base at most twice the child, and the saving at least max(64, ceil(independent length / 8)). A point may read one extra anchor frame; full replay still verifies the whole object.\n",
                "  planned: choose disjoint eligible references that maximize total frame bytes saved versus independent storage in each new range.\n",
                "  adaptive: keep at least 7/8 of that maximum saving while favoring independent reads of recent hits. Only the last 4096 successful main point positions since bind count, including repeats. No keys, payloads, misses, scans or other branches are recorded. A later change in demand can make reads more expensive.\n",
                "For link i->j, g = independent_len[j]-delta_len[j], extra = max(0, independent_len[i]+116+36*range_width-g), cost = hits[j]*extra and score = 8*g - min(g,cost). planned counts hits as zero. Break score ties by higher raw saving, then skip the later link.\n\n",
                "{\"op\":\"packing\"} reports store_id, head, through, mode, packed_layout, batches, transactions, independent, temporal, unchanged, input_bytes (compact-only baseline), output_bytes, saved_bytes and anchor_bytes (stored anchor lengths, not measured reads).\n",
                "{\"op\":\"packing_plan\"} reports store_id, head, through, mode, capacity (4096 for adaptive, else 0), observations, resident, evicted, batches, transactions, candidates, selected, candidate_reads, selected_reads, independent_bytes (independent baseline), output_bytes, saved_bytes, greedy_saved_bytes, optimal_saved_bytes, read_cost_bytes, penalty_units and score_units. Only planned and adaptive report installed plan work. Counters reset at bind; stored decisions do not.\n\n",
                "--tier-dir DIR moves sealed ranges to a separate existing directory. Back up first: after the first move the directory is REQUIRED to reopen this store. Use durable storage; this is not a replica. --tier-ms is 1..=60000 between moves (default 25); --tier-paused keeps the attachment but stops external movement. Both require --tier-dir, --tier-pool or --tier-code and cannot be combined.\n\n",
                "--tier-pool DIR moves each sealed range to three verified copies, one slot in each of three distinct pairs of the existing real directories slot-0..slot-7 below DIR. It replaces --tier-dir and the two flags are mutually exclusive. Any two pairs can disappear without removing every copy, but two local directories are not independent failure domains. A degraded open tolerates missing slot directories affecting at most two of the pairs (0,1), (2,3), (4,5) and (6,7), serves files from another verified member and performs no transfer or backfill: serve it with --tier-paused. All eight slot directories must exist for repair. --mirror-dir is refused with a pool.\n\n",
                "--tier-code DIR moves each sealed range to four shards, one in each pair of the existing real directories slot-0..slot-7 below DIR, under the systematic (4,2) code. It replaces --tier-dir and --tier-pool and the three are mutually exclusive. Role i=0..3 goes to group g=(digest[0]+i)%4 as <64 hex>.q42 with ceil(length/2) bytes: A is the even bytes, B the zero-padded odd bytes, P=A xor B and Q=A xor xtime(B) over GF(256) polynomial 0x11d. Any two intact assigned shards reconstruct the original. Whole reads verify the object digest; proven points verify the selected frame digest. Up to two pairs may be missing with --tier-paused at launch; a degraded open performs no transfer or backfill. All eight slot directories must exist for repair except a pair named by --withhold. --mirror-dir is refused with a code pool.\n\n",
                "--code-placement digest|cycle|balanced|online|window requires --tier-code. Verify a portable backup first. The first cycle or balanced transfer installs a 108-byte durable marker and new locator tags. Older operators cannot open that store, even for backup. An external prefix cannot switch mode.\n",
                "  digest: use slot 2g+((digest[1]>>g)&1) for group g. This is the default on a new tier.\n",
                "  cycle: take the zero-based range ordinal modulo eight. Periodic large ranges can concentrate on one bucket.\n",
                "  balanced: use the bucket with the fewest accumulated half-shard bytes, breaking ties by lowest bucket number.\n",
                "  online: keep all sixteen slot masks available and choose immediately, by the lexicographically lowest six affected two-group link loads sorted descending, then the lowest mask load, then the lowest numeric mask. It publishes exactly one sealed range at a time.\n",
                "  window: keep a rolling window of the at most nine currently sealed ranges including the selected one, place in descending weight order and try at most 32 improvements, then publish only the first choice without waiting for a fuller window.\n",
                "For cycle and balanced, bits 0, 1, 2 of the bucket and their parity select the slot low bit of groups 0..3. For online and window the slot low bits are bits 0..3 of the chosen mask. Omit the flag to inherit a committed placement. Readiness echoes code_placement, null without a coded binding. Use status --code-layout or {\"op\":\"code_placement\"} for the assigned loads and {\"op\":\"code_window\"} for the live window. Portable restore removes external placement.\n\n",
                "online and window install a 172-byte durable marker on first transfer. Older operators cannot open it, even for backup. To change placement, restore a verified portable backup into a fresh store and tier.\n",
                "Use {\"op\":\"code_replay\",\"after\":0,\"ranges\":32} to check a mapped prefix without reading shards. Follow next on one persistent connection, 1..=256 ranges per call. This does not replace a full audit.\n\n",
                "--code-extent-ranges N requires --tier-code and opts into immutable grouped files, N sealed ranges per group, 2..=256. It must be chosen before the first external transfer; omitting it inherits the committed layout (or the conventional one-range layout) and never changes it. A populated slot then holds one <64 hex>.qex file per group carrying the original half-shards of its ranges concatenated per slot with no header, so the logical range and coded frame stay the sparse-read and authentication units. The first grouped transfer installs a 64-byte durable marker and costs 76 reference bytes per range; older operators cannot open such a store, even for backup, so back up first. A grouped layout cannot be selected on an existing external prefix. Grouped transfers always build the durable frame proofs, including under --tier-read whole or auto, so a proven point read may fetch only its own frame and still verifies the whole object on a whole read. Readiness adds code_extent_ranges only when the effective width is above zero, so older clients keep their exact v1 line; status --extent-layout and {\"op\":\"code_extents\"} report it read-only.\n\n",
                "--code-scrub-ms N requires --tier-code and sets the interval between automatic scrub steps of the immutable coded prefix, 1..=60000 milliseconds. The prefix is repaired and verified in the background while the server keeps serving, so coverage is asynchronous and a status can report a shorter prefix than head or than the very latest sealed range. It repeats snapshot-prefix sweeps: each sweep fixes the external prefix it started from, reads every range in order, reconstructs each object from two verified shards, rewrites missing, short, over-long or mismatched shards from those verified bytes and rechecks the written shard. A healthy sweep writes nothing. A degraded bind with --tier-paused and exactly one whole pair of slot directories missing runs one automatic repair and verification of the three available groups, then waits in phase waiting with held_group set to the missing group and passes 0; no range is credited while a group is held. Restore that pair's two directories and only then send {\"op\":\"code_scrub_return\",\"group\":G}; it checks the bindings, uses G for maintenance only, verifies G with one helper per range, repairs what is missing and parks in complete. Foreground membership stays degraded until a normal rebind. Readiness echoes code_scrub_ms only when the scrub is enabled, so older clients keep their exact v1 line. {\"op\":\"code_scrub\"} reports the live status and {\"op\":\"code_scrub_return\"} answers true only when admitted; coverage stays asynchronous either way.\n\n",
                "--code-scrub-batch N and --code-scrub-lanes N require an explicit --code-scrub-ms. A turn then handles N physical units, 1..=256, where one unit is a single coded group when grouped extents are installed and one range otherwise; lanes is 1..=8 bounded parallel units and must not exceed batch. Both default to 1, which is the previous one-range-per-interval scrub. Readiness adds code_scrub_batch and code_scrub_lanes only when either is above 1, so older clients keep their exact line. {\"op\":\"code_workers\"} reports store_id, head, transfers, max_transfer_ranges, max_transfer_bytes, scrub_batch, scrub_lanes, turns, units, max_batch_units, max_live_lanes, max_batch_bytes, scrub_us and max_scrub_us; transfers counts installed groups during this bind or one per conventional range, and scrub_batch and scrub_lanes are zero when the scrub is disabled.\n\n",
                "--tier-read whole|frame|auto requires --tier-dir, --tier-pool or --tier-code. whole (default) verifies the full external range. With a catalog proof, frame reads exactly one original transaction for independent records. A temporal reference also reads its verified anchor. The first durable proof changes the catalog, so back up first. auto uses existing proofs or learns from a whole-range miss, keeping only the verification record in memory. Hits fetch and verify every required frame. --tier-cache-bytes N (1..=16777216, default 1048576) limits resident encoded records and requires auto. Eviction or restart loses that transient proof. Audits remain whole. --tier-paused stops transfers and durable proof builds, not reads, transient learning or local indexing. A portable backup restores without the tier directory.\n\n",
                "--share-proofs reuses one verified catalog or transient proof record for the extra anchor frame of a temporal reference, so a dependent point visits one record instead of two. It requires --tier-dir, --tier-pool or --tier-code and an explicit --tier-read frame or auto, and is refused otherwise. Both proven frames, every digest, the anchor decode and all whole-object checks remain. {\"op\":\"tier_proofs\"} reports store_id, head, through, mode, shared, catalog_lookups/catalog_bytes, cache_lookups/cache_bytes, frame_reads/frame_bytes, anchor_reads/anchor_bytes and reuses/reused_bytes since bind. Counts cover successful sparse proof-served frames only: frame_reads = catalog_lookups + cache_lookups + reuses, anchor_reads is a subset of frame_reads, and reuses equals anchor_reads only while sharing; whole, local and hot reads stay zero. A proof record costs 116 + 36 * range width bytes including its locator.\n\n",
                "--mirror-dir DIR keeps a verified second copy of external ranges in an existing directory outside ROOT and --tier-dir. Requires --tier-dir. Pausing movement with --tier-paused does not stop explicitly requested protection. --mirror-ms sets spacing per range (1..=60000 ms, default 1000). --mirror-max-bytes bounds the protected prefix in whole objects (positive, default unlimited). A capped suffix stays pending. The mirror does not protect the catalog or hot writes, and two paths need not have independent failure domains. Back up first. Example: qoredb serve ROOT --socket /run/q.sock --tier-dir /data/tier --tier-paused --mirror-dir /data/mirror --mirror-ms 250 --mirror-max-bytes 1048576.\n",
            )
        }
        Some("request") => {
            "usage: qoredb request [FILE|-] --socket PATH [--pretty]\n\nSubmit one JSON operation to a local server, e.g. {\"op\":\"info\"}; {\"op\":\"maintenance\"} reports index progress, {\"op\":\"partitions\"} reports sealed ranges, backlog and movement costs, {\"op\":\"tier\"} reports external tier movement with its options, and {\"op\":\"tier_reads\"} reports the external read mode, durable proof coverage, backfill progress and frame/whole read counters; {\"op\":\"tier_cache\"} reports the demand-driven auto read cache budget and its memory-only verification counters. {\"op\":\"tier_proofs\"} reports proof-served sparse reads since bind: store_id, head, indexed through, mode (whole, frame or auto) and shared, then catalog_lookups/catalog_bytes, cache_lookups/cache_bytes, frame_reads/frame_bytes, anchor_reads/anchor_bytes and reuses/reused_bytes. frame_reads = catalog_lookups + cache_lookups + reuses; anchor_reads is a subset and reuses equals anchor_reads only while --share-proofs is on; cache_lookups counts successful transient hits, not misses; whole, local and hot reads are zero. {\"op\":\"tier_mirror\"} reports explicitly requested tier protection: effective options (null when the server was started without --mirror-dir), external_through/external_ranges/external_bytes for the attached tier, verified high-water through/ranges/bytes since bind, completed passes, pending until the whole external prefix is checked (also while limited), checked_ranges, primary and mirror read bytes, written_bytes, created/repaired_primary/repaired_mirror object counts and bounded work_us/max_work_us. It repeats one immutable range per interval and stays enabled while --tier-paused. {\"op\":\"tier_pool\"} reports the rotated triple pool: store identity, head, external_coverage, enabled with its available slot mask and three enabled replicas, and its verified read, missing, corrupt, failover, created, reused, written and read-back counters, all reset on bind and zero without a pool. {\"op\":\"tier_code\"} reports the systematic (4,2) coded pool: store identity, head, external coverage, enabled with its available slot mask and four enabled shards, shard reads, missing objects, invalid lengths, pair checks and rejections, verified reads and read bytes, per-slot read bytes, and created, reused, written and read-back counters, all reset on bind and zero without a code pool. {\"op\":\"code_scrub\"} reports the opt-in coded scrub: store_id, head, external_through, external_ranges, external_bytes, interval_ms (null when the scrub is disabled), phase (disabled, idle, scanning, waiting, returning or complete), held_group (null unless a group is held or was returned), target_through, target_ranges, through, ranges, passes, verified_through, verified_ranges, work and return_work. through and ranges describe the current phase; verified_through and verified_ranges are the last fully completed prefix, including an initially absent group, and stay zero while waiting. work and return_work are cumulative per bind and each carries scanned_ranges, shard_bytes (the sum of ceil(length/2) over the scanned ranges), record_bytes, route_bytes, pair_checks, pair_rejections, members (eight existing per-slot work records) and work_us/max_work_us. {\"op\":\"code_scrub_return\",\"group\":G} returns the held group G 0..=3 and answers true when admitted; coverage stays asynchronous and the status phase reports whether the return is still running. {\"op\":\"code_extents\"} reports the opt-in grouped extent layout read-only: store_id, head, external_through, external_ranges, external_bytes, width (0 when no grouped layout is committed), durable, extents, files, coded_bytes, marker_bytes (64 when durable) and reference_bytes (76 per range); status --extent-layout prints the same report. {\"op\":\"code_workers\"} reports coded work for this bind: store_id, head, transfers, max_transfer_ranges, max_transfer_bytes, scrub_batch, scrub_lanes (zero when the scrub is disabled), turns, units, max_batch_units, max_live_lanes, max_batch_bytes, scrub_us and max_scrub_us. {\"op\":\"compaction\"} reports opt-in compact sealing: enabled per bind, durable compact_layout, sealed batches/transactions, compacted and preserved frames, and input/output/saved body envelope bytes for newly sealed ranges only; counters are zero without --compact-frames. {\"op\":\"packing\"} reports opt-in frame packing: store_id, head, through, mode, durable packed_layout, sealed batches and transactions classified as independent, temporal or unchanged, input_bytes as the equivalent compact winner bytes of installed non-hot frames, output_bytes as actually stored, saved_bytes, and anchor_bytes as the stored lengths of anchors referenced by installed temporal records; counters are zero without --frame-packing. {\"op\":\"packing_plan\"} reports the seal-time placement plan: store_id, head, through, mode, capacity (4096 for adaptive, else 0), observations, resident and evicted entries, batches, transactions, candidates, selected, candidate_reads, selected_reads, independent_bytes, output_bytes, saved_bytes, greedy_saved_bytes, optimal_saved_bytes, read_cost_bytes, penalty_units and score_units; planning counters are zero unless planned or adaptive is enabled. {\"op\":\"code_placement\"} reports the coded placement read-only: store_id, head, external_through, external_ranges, external_bytes, enabled (coded attachment), mode, durable (true only for an installed cycle, balanced, online or window marker), marker_bytes (108 when durable for cycle or balanced, 172 for online or window, else 0), odd_ranges, bucket_bytes and slot_bytes (eight entries each), and peak_link_bytes; online and window add mask_bytes, sixteen half-shard loads whose bits 0..3 are the four slot low bits, with bucket_bytes[i] = mask_bytes[i]+mask_bytes[i+8]. Only a durable marker reports nonzero bucket, slot or link loads. {\"op\":\"code_window\"} reports the live mask-window decision device since bind: store_id, head, external_through, external_ranges, mode, limit (1 online, 9 window, 0 for digest, cycle and balanced), decisions, visible_ranges, preview_ranges, preview_bytes, max_visible, max_backlog, edits, planning_us, max_planning_us, last_visible and last_mask (null before the first decision after a bind). Each newly visited later sealed range is charged its full encoded length once for preview. It reports zero counters and null positions unless online or window is installed, and it makes no timing promise. Default input is stdin. Use the persistent Rust client for interactive transactions."
        }
        Some("session") => session::HELP,
        Some("stop") => {
            "usage: qoredb stop --socket PATH\n\nStop accepting connections, finish admitted work and close the local store."
        }
        Some("init") => {
            "usage: qoredb init ROOT [--cache-bytes N] [--recovery-mode scan|allocator-snapshot] [--pretty]\n\nCreate a new store at ROOT and print its StoreInfo. Recovery mode defaults to scan and is persisted in StoreInfo.recovery_mode."
        }
        Some("status") => {
            "usage: qoredb status ROOT [--tier | --partitions | --frame-index | --code-layout | --extent-layout] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR] [--cache-bytes N] [--pretty]\n\nOpen ROOT and print StoreInfo (store_id, head, events, logical and stored frame bytes). --tier prints durable external coverage and byte counts instead, the rotated triple pool report when opened with --tier-pool, or the systematic (4,2) code report when opened with --tier-code. --partitions prints all sealed ranges and the active tail. --frame-index prints durable frame-proof coverage: head, external coverage, proof range counts and proof bytes. --code-layout requires --tier-code and prints the coded placement read-only: store_id, head, external_through, external_ranges, external_bytes, enabled, mode (digest, cycle, balanced, online or window), durable, marker_bytes (108 for a cycle or balanced marker, 172 for an online or window marker, else 0), odd_ranges, bucket_bytes, slot_bytes and peak_link_bytes; online and window add mask_bytes, sixteen half-shard byte loads for the masks whose bits 0..3 are the four slot low bits, with bucket_bytes[i] equal to mask_bytes[i]+mask_bytes[i+8]. --extent-layout requires --tier-code and prints the grouped extent layout with the same shape as {\"op\":\"code_extents\"}: store_id, head, external_through, external_ranges, external_bytes, width (0 when no grouped layout is committed), durable, extents, files, coded_bytes, marker_bytes (64 when durable, else 0) and reference_bytes (76 per range). It is mutually exclusive with --tier, --partitions, --frame-index and --code-layout. These layouts require --tier-dir, --tier-pool or --tier-code once data is external."
        }
        Some("recover") => {
            "usage: qoredb recover ROOT [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nExplicitly run full store repair on ROOT and print the observed report. This is the only command that may perform a full repair; ordinary reads and ingest require a bounded open."
        }
        Some("repair-tier") => {
            concat!(
                "usage: qoredb repair-tier ROOT --tier-dir DIR --mirror-dir DIR [--after N] [--ranges N] [--cache-bytes N] [--pretty]\n\n",
                "Explicit offline repair of the protected external prefix. Both DIR arguments are required, must not be empty and must differ from each other and from ROOT. Opens ROOT with backend recovery (that is why it is separate from ordinary reads) and verifies the sealed ranges against both copies, renewing any missing or damaged object from the uniquely valid bytes of the other side. A missing or damaged mirror object is created or renewed rather than refused; the mirror directory itself must already exist as a separate real directory.\n\n",
                "--after N resumes at a range endpoint (default 0) and must be one; any other value is refused. --ranges N is the number of sealed ranges checked by this pass, 1..=256 (default 32), and bounds the work. The report echoes after and next: next is the next endpoint to pass to --after, or null when the prefix is complete. Output is one JSON report with the same accounting as the live tier_mirror status: store_id, head, external_through/external_ranges/external_bytes, after, verified through, checked_ranges, primary and mirror read bytes, written_bytes, created/repaired_primary/repaired_mirror counts.\n\n",
                "Example: qoredb repair-tier ROOT --tier-dir /data/tier --mirror-dir /data/mirror --ranges 8 --pretty\n\n",
                "Caveats: this reads both copies and may rewrite either; run it with the server stopped and back up first. Two local directories are not independent failure domains, and this does not qualify multi-PB retention or cross-site publication.",
            )
        }
        Some("repair-pool") => {
            concat!(
                "usage: qoredb repair-pool ROOT --tier-pool DIR [--member N [--donors first|balanced [--donor-load B0,...,B7]] | --source-dir DIR] [--after N] [--ranges N] [--cache-bytes N] [--pretty]\n\n",
                "Explicit offline repair of the rotated triple pool. --tier-pool DIR is required and all eight real directories slot-0..slot-7 must exist. Normal repair verifies all three copies of each selected sealed range and renews missing or damaged regular files from verified bytes. --tier-dir is not accepted here. No source file is mutated.\n\n",
                "--after N resumes at an external range boundary (default 0). --ranges N bounds one pass to 1..=256 sealed ranges (default 32). --member N constrains the pass to one slot index 0..=7: only that member is checked, and a donor is read only when its copy must be renewed. --source-dir DIR instead names an existing legacy primary directory as the required, verified, read-only source used to seed an empty pool; it cannot be combined with --member.\n\n",
                "--donors defaults to first, the original first-available donor. Giving --donors explicitly requires --member. balanced probes the target first, reads only the non-target donor with the lower prior plus actual byte charge, uses placement order to break ties, and adds the actual non-target read bytes to the returned donor_load with saturating addition. --donor-load takes exactly eight comma-separated nonnegative decimal u64 values from the previous report's donor_load (default eight zeros) and requires an explicit --donors balanced. No unneeded donor or extra read is charged.\n\n",
                "The report carries store_id, head, external_through/external_ranges/external_bytes, after, through, next (null when the prefix is complete), member (null for normal repair), scanned_ranges, selected_ranges/selected_bytes, source_read_bytes and one entry per member with checked, missing, damaged, created, repaired, read_bytes, written_bytes and readback_bytes. A balanced member report adds top-level donor_load for the next page.\n\n",
                "Examples: qoredb repair-pool ROOT --tier-pool /data/pool --ranges 8 --pretty; qoredb repair-pool ROOT --tier-pool /data/pool --member 3 --donors balanced --donor-load 0,0,0,0,0,0,0,0 --ranges 1\n\n",
                "Caveats: this reads and may rewrite pool copies; run it with the server stopped and back up first. Eight local directories are not independent failure domains.",
            )
        }
        Some("repair-code") => {
            concat!(
                "usage: qoredb repair-code ROOT --tier-code DIR [--after N] [--ranges N] [--source-dir DIR | --group G [--withhold H]] [--reflink-repair] [--cache-bytes N] [--pretty]\n\n",
                "--reflink-repair is for grouped coded extents only, not --source-dir. For a fully checked file with some intact and some damaged pieces, try a private copy-on-write clone, patch the bad pieces and verify the entire replacement. Unsupported filesystems, missing files and invalid lengths use whole-file replacement. The reflink object reports cloned_files, cloned_bytes, patched_pieces, patched_bytes and unsupported fallback_files and fallback_bytes. written_bytes counts submitted payload, not device writes.\n\n",
                "Explicit offline repair of the systematic (4,2) coded pool. --tier-code DIR is required; --tier-dir and --tier-pool are not accepted. ROOT is opened with backend recovery (that is why this is separate from ordinary reads), so run it with the server stopped and back up first. No source file is mutated.\n\n",
                "Each sealed range is stored as four shards, one in each pair (0,1), (2,3), (4,5) and (6,7) of the real directories slot-0..slot-7 below DIR. Role i=0..3 belongs to group g=(digest[0]+i)%4 at slot 2g+((digest[1]>>g)&1), as <whole lowercase 64 hex>.q42 holding ceil(length/2) bytes: A is the even bytes, B the zero-padded odd bytes, P=A xor B, and Q=A xor xtime(B) over GF(256) polynomial 0x11d. Any two shards reconstruct the whole object byte for byte; every byte is verified against the whole-object digest, so no surviving shard or stored path is trusted on its own.\n\n",
                "--after N resumes at an external range boundary (default 0). --ranges N bounds one pass to 1..=256 sealed ranges (default 32). The default pass scrubs all four shards of each selected range against the reconstructed whole object and rewrites any missing, short, over-long or mismatched shard from verified shard bytes; all eight slot directories must exist. A healthy pass writes nothing.\n\n",
                "When the pool was written with grouped extent files (serve --code-extent-ranges N), a pass still counts logical ranges but works in whole groups of N ranges: --ranges must cover at least one complete group and a pass stops at the next group boundary, and --after must name a group boundary. Both rules apply on the store's committed width, not the flag. status --extent-layout --tier-code DIR reports that width. Every proof, rebuild and read-back still happens per logical range inside the group file.\n\n",
                "--source-dir DIR names an existing verified legacy single-directory tier as the required, read-only seed. It checks all four shards per selected range, writes only missing or damaged shards and cannot be combined with --group. --group G rebuilds only the assigned shard of pair G for each selected range. --withhold H excludes a second pair from body reads and repairs; every other pair must be present. --withhold requires --group, and --group and --withhold must name different pairs; identical values, a pair outside 0..=3, and --group with --source-dir are refused before any store is opened.\n\n",
                "The report carries store_id, head, external_through/external_ranges/external_bytes, after, through, next (null when the prefix is complete), group and withhold (null when not selected), scanned_ranges, shard_bytes (the sum of ceil(length/2) over the scanned ranges), source_read_bytes, pair_checks, pair_rejections, and eight member entries with checked, missing, damaged, created, repaired, read_bytes, written_bytes and readback_bytes.\n\n",
                "Examples: qoredb repair-code ROOT --tier-code /data/code --ranges 8 --pretty; qoredb repair-code ROOT --tier-code /data/code --group 2 --withhold 3; qoredb repair-code ROOT --tier-code /data/code --source-dir /data/legacy-tier\n\n",
                "Caveats: this reads shards and may rewrite them, so back up first. Eight local directories below one root are not independent failure domains, any two surviving pairs are a recovery condition rather than a bandwidth guarantee, and this does not qualify multi-PB retention or cross-site publication.",
            )
        }
        Some("pin") => {
            "usage: qoredb pin ROOT [--branch NAME] [--at SEQUENCE] [--cache-bytes N] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nRecord and print a pinned Cut. Without --at the current head is pinned. With --branch NAME, print a BranchCut pinned at the named branch's head (or --at SEQUENCE)."
        }
        Some("point") => {
            "usage: qoredb point ROOT ENTITY [--selector latest|oldest|exact:T:O|event-time:EPOCH] [--branch NAME] [--cut FILE | --at SEQUENCE] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPrint one Version as JSON, or null. With --branch NAME, print {cut:BranchCut,version:BranchVersion|null}."
        }
        Some("history") => {
            "usage: qoredb history ROOT ENTITY [--branch NAME] [--after SEQ] [--rows N] [--bytes N] [--examined N] [--cut FILE | --at SEQ] [--envelope] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPage Version history for one entity. Main items are NDJSON (--envelope prints one page object). A named branch always prints one BranchPage with cut and items."
        }
        Some("feed") => {
            "usage: qoredb feed ROOT [--branch NAME] [--after SEQ] [--rows N] [--bytes N] [--examined N] [--cut FILE | --at SEQ] [--envelope] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPage committed Transactions. Main items are NDJSON (--envelope prints one page object). A named branch always prints one BranchPage with cut and items."
        }
        Some("range") => {
            "usage: qoredb range ROOT [--branch NAME] [--cut FILE | --at SEQ] [--rows N] [--bytes N] [--examined N] [--envelope] [--pretty]\n  [--after KEY] or use temporal query flags:\n  [--selector latest|oldest|all|exact:T:O|event-time:EPOCH | --changes recorded:START:END|event-time:START:END]\n  [--from KEY] [--to KEY] or [--prefix KEY]\n  [--kind live|any|put|restore|delete] [--contains TEXT] [--cursor TOKEN] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPage versions in entity-key order. With no query flags, main emits NDJSON and a named branch emits a BranchPage. Query flags select one JSON page on either branch. Intervals exclude END. Filters apply after selection. Repeat the same query with --cursor until next is null, including after an empty page."
        }
        Some("ingest") => {
            "usage: qoredb ingest ROOT INPUT [--request-id-prefix P] [--max-line-bytes N] [--limit N] [--continue-on-error] [--progress-every N] [--storage-model MODEL] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nStream NDJSON commit requests from INPUT ('-' is stdin). Each line is one transaction: {\"request_id\":\"id\",\"mutations\":[...]}. Without request_id, --request-id-prefix generates PREFIX/<physical line>. Lines are bounded; only one line is held in memory. Prints a JSON summary; exit status is 1 if any record failed."
        }
        Some("transact") => {
            "usage: qoredb transact ROOT INPUT (--cut FILE | --at SEQUENCE) [--branch NAME] [--pretty] [--cache-bytes N] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nSubmit one guarded transaction request from INPUT ('-' is stdin, at most 8 MiB) at an explicit base cut. Request: {\"request_id\":\"id\",\"conditions\":[...],\"mutations\":[...]} with conditions tagged by kind: unchanged, version, absent, range, empty or head. A committed or read_only outcome is written to stdout; a conflict is written and then exits 3. With --branch NAME the base is a BranchCut and retries are scoped to that branch. Replaying identical inputs returns the retained outcome; reusing a request_id with different inputs is an error."
        }
        Some("outcome") => {
            "usage: qoredb outcome ROOT REQUEST_ID [--branch NAME] [--pretty] [--cache-bytes N] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPrint the retained TransactionOutcome for REQUEST_ID, or null if it was never submitted. With --branch NAME print that branch's BranchOutcome. A retained conflict still exits 0."
        }
        Some("fork") => {
            "usage: qoredb fork ROOT NAME [--from PARENT] [--at SEQ | --cut FILE] [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nCreate a named branch from PARENT (default main) at an optional branch cut. Without --at/--cut the parent head is pinned. Same-name, same-parent, same-base forks are idempotent; no merging, dropping or reclamation is provided."
        }
        Some("branches") => {
            "usage: qoredb branches ROOT [--after NAME] [--rows N] [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPage named branches in name order. --rows is 1..=256 (default 64); main is implicit and not listed."
        }
        Some("import") => {
            "usage: qoredb import ROOT MANIFEST CURSOR_DIR [--start] [--limit N] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nDurably import verified chunked NDJSON from the manifest's parent directory. MANIFEST has schema qoredb.import/v1 with namespace and chunks[{file,bytes,sha256}]. Each chunk is copied to a private spool and must match its declared size and SHA-256 before its first line commits. Progress is checkpointed to CURSOR_DIR (outside ROOT and the source directory) after durable receipts. Without --start an existing cursor is resumed. --start initializes only an empty CURSOR_DIR and never replaces existing state; use a different fresh directory to restart. --limit N stops after N new transactions. Prints one JSON summary."
        }
        Some("source-check") => {
            "usage: qoredb source-check INPUT --max-bytes N [--max-line-bytes N] [--request-id-prefix PREFIX]\n\nRead-only structural preflight of a named normalized NDJSON source. Refuses a source larger than --max-bytes before reading, streams a SHA-256 over every raw byte consumed, and counts candidate records, candidate logical payload bytes, and malformed, oversized and blank frames. It never opens a store. Duplicate request IDs, existing state, entity history, retention and capacity are not validated."
        }
        Some("audit") => {
            "usage: qoredb audit ROOT [--branch NAME] [--cut FILE | --at SEQ] [--after SEQ] [--rows N] [--bytes N] [--examined N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPage transaction audit metadata: cut, after, next, transactions, events, logical payload bytes and decoded bytes, with index/retry consistency checks. A named branch prints its BranchPage over branch ancestry and local writes."
        }
        Some("release-audit") => {
            "usage: qoredb release-audit ROOT [--cache-bytes N]\n\nOffline non-mutating audit of one standalone local ordinary store on main. Pins the current head once in one bounded open, streams audit pages from 0 to completion checking contiguity and totals against StoreInfo, then streams committed feed transactions into a domain-separated SHA-256 over canonical per-transaction records including payload. Prints one flat JSON object with schema qoredb/release-audit/v1; never prints raw payloads. Accepts no tiers, branches or cuts. The engine has no read-only open: this uses a writable open that refuses full repair, so stop any running server first."
        }
        Some("subscribe") => {
            "usage: qoredb subscribe ROOT NAME [--after SEQ] [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nCreate a durable named subscription starting after SEQ (default 0) and print its SubscriptionStatus. Re-subscribing the same name at the same original start is idempotent; a different start is an error."
        }
        Some("subscription") => {
            "usage: qoredb subscription ROOT NAME [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPrint the SubscriptionStatus for NAME: started_after, acknowledged, pending_through, head and lag. An unknown name is an error."
        }
        Some("poll") => {
            "usage: qoredb poll ROOT NAME [--rows N] [--bytes N] [--examined N] [--wait-ms N] [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nPoll one page of committed transactions after the acknowledged position and print one Delivery object. --wait-ms defaults to 0: probe immediately. With 1..=60000 the store is closed between bounded attempts so an independent CLI can open and write while waiting. Delivery is at-least-once; a pending page redelivers unchanged until acked."
        }
        Some("ack") => {
            "usage: qoredb ack ROOT NAME TOKEN [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nAcknowledge a Delivery token and print the updated SubscriptionStatus. Re-acknowledging the last token is safe; a token from another subscription is rejected."
        }
        Some("index") => {
            "usage: qoredb index ROOT [--time] [--status | [--rebuild] [--limit N]] [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nBuild or resume the text index. --time instead verifies existing event-time entries on older stores. --status only reports coverage (null if absent). --rebuild resets derived text data only; unavailable with --time. --limit bounds transactions processed. Once caught up, commits maintain the index automatically."
        }
        Some("search") => {
            "usage: qoredb search ROOT TEXT [--selector latest|oldest|exact:T:O|event-time:EPOCH|all] [--branch NAME] [--at SEQ | --cut FILE] [--after TOKEN] [--rows N] [--bytes N] [--examined N] [--scan] [--cache-bytes N] [--pretty] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nSearch committed text at a pinned cut and print one JSON page object. With --after and no explicit cut, the cursor's cut is pinned automatically. --scan forces an exact scan, which is also used when the index does not cover the cut or the selector is event-time/exact. A named branch always searches its ancestry by exact bounded scan."
        }
        Some("backup") => {
            "usage: qoredb backup SOURCE DEST [--max-bytes N] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR]\n\nCreate an offline backup package at DEST and print the report. With --tier-dir, --tier-pool or --tier-code, ranges archived there are re-internalized so the package is self-contained and restores without the external directories."
        }
        Some("verify") => {
            "usage: qoredb verify PACKAGE [--max-bytes N]\n\nVerify an offline backup package and print the report."
        }
        Some("restore") => {
            "usage: qoredb restore PACKAGE DEST [--max-bytes N]\n\nRestore a verified package into DEST and print the report."
        }
        Some("screen") => {
            "usage: qoredb screen ROOT [--entities N] [--events-per-entity N] [--max-events N] [--max-logical-bytes N] [--page-rows N] [--reopen-every N] [--cache-bytes N] [--recovery-mode scan|allocator-snapshot] [--cleanup] [--pretty]\n\nRun a reduced, disposable synthetic workload against a fresh store and print an observable report. The report states explicit logical vs physical bytes and claim \"none\"; it does not qualify any capacity baseline. ROOT must not exist; with --cleanup only the authority and empty root created by this run are removed. Recovery mode defaults to scan."
        }
        Some("version") => "usage: qoredb version",
        _ => {
            "qoredb - QoreDB operator CLI\n\nusage: qoredb COMMAND [ARGS]\n\ncommands:\n  init      Create a store\n  serve     Serve an existing store on a private Unix socket\n  request   Send one JSON operation to a server\n  session   Run interactive transactions over one JSON-lines connection\n  stop      Request graceful server shutdown\n  status    Show store information\n  recover   Explicitly run full store repair\n  repair-tier  Repair the external prefix and its mirror offline
  repair-pool  Repair the rotated triple pool offline\n  repair-code  Repair the systematic (4,2) coded pool offline\n  pin       Record and print a pinned cut\n  point     Read one entity version\n  history   Page entity history\n  feed      Page committed transactions\n  range     Page versions in key order\n  audit     Page transaction audit metadata\n  release-audit  Audit main history and feed digest offline\n  fork      Create a named branch\n  branches  Page named branches\n  subscribe     Create a durable subscription\n  subscription  Show subscription status\n  poll          Poll one delivery page\n  ack           Acknowledge a delivery token\n  index     Build the text index or verify event-time coverage\n  search    Full-text search at a pinned cut\n  ingest    Stream NDJSON commit requests\n  transact  Submit one guarded transaction at an explicit cut\n  outcome   Look up a retained transaction outcome\n  import    Durable resumable verified chunk import\n  source-check  Preflight an NDJSON source without a store\n  backup    Create an offline backup package\n  verify    Verify an offline backup package\n  restore   Restore an offline backup package\n  screen    Run the reduced synthetic workload screen\n  help      Show this help or COMMAND help\n  version   Print the CLI version\n\nAll command output on stdout is JSON. Progress and diagnostics go to stderr.\nUse --help with any command for its flags. Commands that open an existing store accept --tier-dir DIR or, exclusively, --tier-pool DIR or --tier-code DIR for external tier data; a store whose sealed ranges live outside ROOT requires exactly one of them. status --tier prints durable tier information (the pool report with --tier-pool, the code report with --tier-code) and status --frame-index prints durable proof coverage. serve --tier-read whole|frame|auto selects whole-range, per-transaction or demand-driven external point reads; frame builds durable proofs, so back up first. auto keeps only memory-only verification records, bounded by --tier-cache-bytes N. serve --share-proofs requires an explicit --tier-read frame or auto plus an attached tier directory, pool or coded pool, and reuses one verified proof record for both frames of a temporal reference; {\"op\":\"tier_proofs\"} reports that shared lookup and the other sparse proof-served frame counters. serve --compact-frames opts into smaller sealed transaction frames and requires --partition-rows; the first compact range changes the layout, so back up first. serve --frame-packing independent|temporal|planned|adaptive additionally requires --compact-frames: independent stores each sealed frame as its own Zstd-compressed body only when strictly shorter, temporal may reference one earlier same-key put in the same sealed range when no chain is needed and the extra saving clears max(64, ceil(best independent stored length/8)), planned keeps the largest non-adjacent same-key savings without demand, and adaptive weights the same choice by at most the last 4096 successful main-branch point hits per bind; all keep at least 7/8 of the best saving and durably record the winning codec, so back up first. {\"op\":\"packing_plan\"} reports the seal-time candidate, selected and saving counters. serve --tier-pool DIR keeps three verified copies of each sealed range across slot-0..slot-7 and reports tier_pool true; qoredb repair-pool renews them offline. serve --tier-code DIR keeps four (4,2) shards, one per pair, and reports tier_code true; any two shards reconstruct the whole object, a degraded open needs --tier-paused, and qoredb repair-code scrubs, seeds or rebuilds one pair offline. serve --code-scrub-ms N keeps the coded prefix repaired and verified on a 1..=60000 ms interval and reports {\"op\":\"code_scrub\"}; a degraded binding holds one missing group in phase waiting until its two directories exist again and {\"op\":\"code_scrub_return\",\"group\":G} admits an explicit, asynchronous return. serve --code-placement digest|cycle|balanced|online|window requires --tier-code and chooses the coded placement: digest keeps digest byte 0 role groups and digest byte 1 slot bits; cycle maps a sealed range to bucket (zero-based ordinal mod 8); balanced maps it to the bucket with the least accumulated half-shard bytes, lowest number first, with bucket bits 0..2 and their parity choosing the group low bits; online chooses among all sixteen masks immediately by the lexicographically lowest six affected link loads sorted descending, then mask load, then numeric mask, one sealed range at a time; window keeps at most nine currently sealed ranges including the selected one, tries descending-weight placement plus at most 32 improvements and publishes only its first choice without waiting. cycle and balanced install a 108-byte durable marker; online and window install an incompatible 172-byte durable marker that older builds and the 108-byte marker cannot read, so an existing prefix cannot switch mode; omitting the flag inherits the committed placement, and status --code-layout --tier-code DIR plus {\"op\":\"code_placement\"} report the placement fields read-only, thirteen for the original family and fourteen with a mask_bytes census for online and window; {\"op\":\"code_window\"} reports the live window's 17 counters and last choice. serve --code-extent-ranges N requires --tier-code and opts into immutable grouped files of N sealed ranges, 2..=256, chosen before the first transfer and inherited when omitted; a populated slot then holds one <64 hex>.qex file per group carrying the original half-shards concatenated per slot with no header, the layout installs a 64-byte durable marker and charges 76 reference bytes per range, older operators cannot open such a store even for backup, and grouped transfers always build the durable frame proofs, so status --extent-layout and {\"op\":\"code_extents\"} report width, extents, files, coded_bytes, marker_bytes and reference_bytes read-only. serve --code-scrub-batch N (1..=256 physical units per turn) and --code-scrub-lanes N (1..=8, at most the batch) require an explicit --code-scrub-ms and default to 1; {\"op\":\"code_workers\"} reports that bind's transfers, scrub turns and bounded batch and lane counts. serve --mirror-dir DIR also asks for explicit protection of the external prefix in a separate directory; qoredb repair-tier renews both copies offline."
        }
    };
    writeln!(out, "{text}").map_err(|error| Failure::new(error.to_string()))?;
    out.flush().map_err(|error| Failure::new(error.to_string()))
}
