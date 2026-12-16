use crate::{Failure, Result, args::Args, commands, fail, output};
use qoredb::service::{
    Client, FramePacking, MAX_REQUEST, MaintenanceMode, MaintenanceOptions, PartitionOptions,
    Request, Server, ServerOptions, TierOptions, VERSION,
};
use qoredb::{
    CodePlacement, DEFAULT_TIER_CACHE_BYTES, MAX_TIER_CACHE_BYTES, MirrorOptions, TierReadMode,
};
use serde_json::json;
use std::io::{Read, Write};
use std::path::PathBuf;

fn path(args: &Args) -> Result<&str> {
    args.value("socket")
        .filter(|p| !p.is_empty())
        .ok_or_else(|| Failure::usage("--socket PATH is required"))
}

fn maintenance_mode(args: &Args) -> Result<MaintenanceMode> {
    match args.value("maintenance") {
        None => Ok(MaintenanceMode::Off),
        Some("off") => Ok(MaintenanceMode::Off),
        Some("auto") => Ok(MaintenanceMode::Auto),
        Some("eager") => Ok(MaintenanceMode::Eager),
        Some(other) => Err(Failure::usage(format!(
            "--maintenance must be off, auto or eager, got {other:?}"
        ))),
    }
}

fn maintenance(args: &Args) -> Result<MaintenanceOptions> {
    let mode = maintenance_mode(args)?;
    if matches!(mode, MaintenanceMode::Off)
        && (args.has("maintenance-rows") || args.has("maintenance-ms"))
    {
        return Err(Failure::usage(
            "--maintenance-rows and --maintenance-ms require --maintenance auto or eager",
        ));
    }
    let defaults = MaintenanceOptions::default();
    let options = MaintenanceOptions {
        mode,
        rows: args
            .optional_usize("maintenance-rows")?
            .unwrap_or(defaults.rows),
        interval_ms: args
            .optional_u64("maintenance-ms")?
            .unwrap_or(defaults.interval_ms),
    };
    options
        .validate()
        .map_err(|error| Failure::usage(error.to_string()))?;
    Ok(options)
}

fn partition(args: &Args) -> Result<Option<PartitionOptions>> {
    let Some(rows) = args.optional_usize("partition-rows")? else {
        if args.has("hot-rows") || args.has("partition-ms") {
            return Err(Failure::usage(
                "--hot-rows and --partition-ms require --partition-rows",
            ));
        }
        return Ok(None);
    };
    let defaults = PartitionOptions::default();
    let policy = PartitionOptions {
        rows,
        hot_rows: args.optional_u64("hot-rows")?.unwrap_or(defaults.hot_rows),
        interval_ms: args
            .optional_u64("partition-ms")?
            .unwrap_or(defaults.interval_ms),
    };
    policy
        .validate()
        .map_err(|e| Failure::usage(e.to_string()))?;
    Ok(Some(policy))
}

fn tier(args: &Args) -> Result<Option<TierOptions>> {
    let attached = !matches!(commands::attachment(args)?, commands::Attachment::Local);
    let interval_ms = args.optional_u64("tier-ms")?;
    let paused = args.has("tier-paused");
    if !attached {
        if interval_ms.is_some() || paused {
            return Err(Failure::usage(
                "--tier-ms and --tier-paused require --tier-dir, --tier-pool or --tier-code",
            ));
        }
        return Ok(None);
    }
    if paused && interval_ms.is_some() {
        return Err(Failure::usage(
            "--tier-ms cannot be combined with --tier-paused",
        ));
    }
    let options = TierOptions {
        interval_ms: interval_ms.unwrap_or(TierOptions::default().interval_ms),
        paused,
    };
    options
        .validate()
        .map_err(|error| Failure::usage(error.to_string()))?;
    Ok(Some(options))
}

struct TierMirror {
    directory: PathBuf,
    options: MirrorOptions,
}

fn mirror(args: &Args, root: &str) -> Result<Option<TierMirror>> {
    let directory = match args.value("mirror-dir") {
        None => None,
        Some("") => return Err(Failure::usage("--mirror-dir must not be empty")),
        Some(dir) => Some(PathBuf::from(dir)),
    };
    let interval_ms = args.optional_u64("mirror-ms")?;
    let max_bytes = args.optional_u64("mirror-max-bytes")?;
    let Some(directory) = directory else {
        if interval_ms.is_some() || max_bytes.is_some() {
            return Err(Failure::usage(
                "--mirror-ms and --mirror-max-bytes require --mirror-dir",
            ));
        }
        return Ok(None);
    };
    if commands::tier_code(args)?.is_some() {
        return Err(Failure::usage(
            "--mirror-dir cannot be combined with --tier-code",
        ));
    }
    if commands::tier_pool(args)?.is_some() {
        return Err(Failure::usage(
            "--mirror-dir cannot be combined with --tier-pool",
        ));
    }
    let tier_dir = commands::tier_dir(args)?
        .ok_or_else(|| Failure::usage("--mirror-dir requires --tier-dir"))?;
    let defaults = MirrorOptions::default();
    let options = MirrorOptions {
        interval_ms: interval_ms.unwrap_or(defaults.interval_ms),
        max_bytes: max_bytes.unwrap_or(defaults.max_bytes),
    };
    options
        .validate()
        .map_err(|error| Failure::usage(error.to_string()))?;
    crate::repair_tier::separate(root, tier_dir, &directory)?;
    Ok(Some(TierMirror { directory, options }))
}

fn frame_packing_label(mode: &FramePacking) -> &'static str {
    match mode {
        FramePacking::Off => "off",
        FramePacking::Independent => "independent",
        FramePacking::Temporal => "temporal",
        FramePacking::Planned => "planned",
        FramePacking::Adaptive => "adaptive",
    }
}

/// Opt-in packing of sealed frames. There is no writable "off" spelling:
/// omitting the flag leaves the previous compact behaviour untouched.
fn frame_packing_mode(args: &Args) -> Result<FramePacking> {
    let mode = match args.value("frame-packing") {
        None => return Ok(FramePacking::Off),
        Some("independent") => FramePacking::Independent,
        Some("temporal") => FramePacking::Temporal,
        Some("planned") => FramePacking::Planned,
        Some("adaptive") => FramePacking::Adaptive,
        Some(other) => {
            // The v17 checker matches the basic-mode diagnostic.
            return Err(Failure::usage(format!(
                "for basic sealing --frame-packing must be independent or temporal, got {other:?}; \
                 for range planning choose planned or adaptive"
            )));
        }
    };
    if !args.has("compact-frames") {
        return Err(Failure::usage("--frame-packing requires --compact-frames"));
    }
    Ok(mode)
}

fn tier_read_mode(args: &Args) -> Result<TierReadMode> {
    match args.value("tier-read") {
        None => Ok(TierReadMode::Whole),
        Some("whole") => Ok(TierReadMode::Whole),
        Some("frame") => Ok(TierReadMode::Frame),
        Some("auto") => Ok(TierReadMode::Auto),
        Some(other) => Err(Failure::usage(format!(
            "--tier-read must be whole, frame or auto, got {other:?}"
        ))),
    }
}

/// Opt-in coded placement. There is no writable "off" spelling: omitting the
/// flag inherits the committed placement and never activates a new one.
fn code_placement_mode(args: &Args) -> Result<Option<CodePlacement>> {
    let Some(raw) = args.value("code-placement") else {
        return Ok(None);
    };
    let mode = match raw {
        "digest" => CodePlacement::Digest,
        "cycle" => CodePlacement::Cycle,
        "balanced" => CodePlacement::Balanced,
        "online" => CodePlacement::Online,
        "window" => CodePlacement::Window,
        other => {
            // The v20 checker matches the original three-mode diagnostic, so it
            // stays the leading sentence and only the family is qualified.
            return Err(Failure::usage(format!(
                "--code-placement must be digest, cycle or balanced, got {other:?}; \
                 those three are the original placement family and online or window are also accepted"
            )));
        }
    };
    if commands::tier_code(args)?.is_none() {
        return Err(Failure::usage("--code-placement requires --tier-code"));
    }
    Ok(Some(mode))
}

fn code_placement_label(mode: &CodePlacement) -> &'static str {
    match mode {
        CodePlacement::Digest => "digest",
        CodePlacement::Cycle => "cycle",
        CodePlacement::Balanced => "balanced",
        CodePlacement::Online => "online",
        CodePlacement::Window => "window",
    }
}

/// Opt-in automatic scrub of the immutable coded prefix. Omitting the flag
/// leaves the prefix untouched, as before.
fn code_scrub_ms(args: &Args, code: bool) -> Result<Option<u64>> {
    let Some(interval_ms) = args.optional_u64("code-scrub-ms")? else {
        return Ok(None);
    };
    if !code {
        return Err(Failure::usage("--code-scrub-ms requires --tier-code"));
    }
    if !(1..=60_000).contains(&interval_ms) {
        return Err(Failure::usage("--code-scrub-ms must be 1..=60000"));
    }
    Ok(Some(interval_ms))
}

fn tier_cache_bytes(args: &Args, mode: TierReadMode) -> Result<Option<usize>> {
    let requested = args.optional_usize("tier-cache-bytes")?;
    if mode != TierReadMode::Auto {
        if requested.is_some() {
            return Err(Failure::usage(
                "--tier-cache-bytes requires an explicit --tier-read auto",
            ));
        }
        return Ok(None);
    }
    let bytes = requested.unwrap_or(DEFAULT_TIER_CACHE_BYTES);
    if !(1..=MAX_TIER_CACHE_BYTES).contains(&bytes) {
        return Err(Failure::usage(format!(
            "--tier-cache-bytes must be 1..={MAX_TIER_CACHE_BYTES}"
        )));
    }
    Ok(Some(bytes))
}

pub fn serve(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "socket",
        "max-clients",
        "idle-ms",
        "serial",
        "cache-bytes",
        "group-size",
        "maintenance",
        "maintenance-rows",
        "maintenance-ms",
        "partition-rows",
        "hot-rows",
        "partition-ms",
        "tier-dir",
        "tier-pool",
        "tier-code",
        "tier-ms",
        "tier-paused",
        "tier-read",
        "tier-cache-bytes",
        "share-proofs",
        "mirror-dir",
        "mirror-ms",
        "mirror-max-bytes",
        "compact-frames",
        "frame-packing",
        "code-placement",
        "code-scrub-ms",
        "no-trim",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let socket = path(args)?;
    let group_size = args.optional_usize("group-size")?.unwrap_or(1);
    if !(1..=8).contains(&group_size) {
        return Err(Failure::usage("--group-size must be 1..=8"));
    }
    let requested_placement = code_placement_mode(args)?;
    let maintenance = maintenance(args)?;
    let partition = partition(args)?;
    let compact_frames = args.has("compact-frames");
    if compact_frames && partition.is_none() {
        return Err(Failure::usage(
            "--compact-frames requires an explicit --partition-rows",
        ));
    }
    let frame_packing = frame_packing_mode(args)?;
    let frame_packing_label = frame_packing_label(&frame_packing);
    let tier = tier(args)?;
    let attachment = commands::attachment(args)?;
    let pool = matches!(attachment, commands::Attachment::Pool(_));
    let code = matches!(attachment, commands::Attachment::Code(_));
    let code_scrub = code_scrub_ms(args, code)?;
    let tier_read = tier_read_mode(args)?;
    if args.has("tier-read") && tier.is_none() {
        return Err(Failure::usage(
            "--tier-read requires --tier-dir, --tier-pool or --tier-code",
        ));
    }
    let cache_bytes = tier_cache_bytes(args, tier_read)?;
    let share_proofs = args.has("share-proofs");
    if share_proofs && (tier.is_none() || tier_read == TierReadMode::Whole) {
        return Err(Failure::usage(
            "--share-proofs requires --tier-read frame or auto",
        ));
    }
    let mirror = mirror(args, root)?;
    let defaults = ServerOptions::default();
    let options = ServerOptions {
        max_clients: args
            .optional_usize("max-clients")?
            .unwrap_or(defaults.max_clients),
        idle_ms: args.optional_u64("idle-ms")?.unwrap_or(defaults.idle_ms),
        serial: args.has("serial"),
    };
    options
        .validate()
        .map_err(|e| Failure::usage(e.to_string()))?;
    let store = commands::open(root, args)?;
    let store = match requested_placement {
        Some(mode) => store.with_code_placement(mode).map_err(fail)?,
        None => store,
    };
    let store = match cache_bytes {
        Some(bytes) => store.with_tier_cache(bytes).map_err(fail)?,
        None if tier.is_some() => store.with_tier_reads(tier_read).map_err(fail)?,
        None => store,
    };
    let store = if share_proofs {
        store.with_shared_proofs().map_err(fail)?
    } else {
        store
    };
    let store = match &mirror {
        Some(mirror) => store
            .with_tier_mirror(&mirror.directory, mirror.options)
            .map_err(fail)?,
        None => store,
    };
    let placement = if code {
        Some(store.code_placement().map_err(fail)?)
    } else {
        None
    };
    let id = store.info().map_err(fail)?.store_id;
    let server = match tier {
        Some(tier) => Server::bind_with_tier(
            store,
            socket,
            options,
            group_size,
            maintenance,
            partition,
            tier,
        ),
        None => match partition {
            Some(policy) => {
                Server::bind_partitioned(store, socket, options, group_size, maintenance, policy)
            }
            None => Server::bind_managed(store, socket, options, group_size, maintenance),
        },
    }
    .map_err(fail)?;
    let server = if compact_frames {
        server.with_compact_sealing().map_err(fail)?
    } else {
        server
    };
    let server = match frame_packing {
        FramePacking::Off => server,
        mode => server.with_frame_packing(mode).map_err(fail)?,
    };
    let server = if args.has("no-trim") {
        server.without_catalog_trim()
    } else {
        server
    };
    let server = match code_scrub {
        Some(interval_ms) => server.with_code_scrub(interval_ms).map_err(fail)?,
        None => server,
    };
    let mut ready = json!({"v":VERSION,"ready":true,"socket":socket,
        "store_id":id,"max_clients":options.max_clients,"idle_ms":options.idle_ms,"serial":options.serial,"group_size":group_size,
        "maintenance":maintenance, "partition":partition, "tier":tier, "tier_pool":pool, "tier_code":code, "tier_read":tier.map(|_|tier_read),
        "tier_cache_bytes":cache_bytes, "share_proofs":share_proofs, "compact_frames":compact_frames, "frame_packing":frame_packing_label, "trim_on_close":!args.has("no-trim"),
        "code_placement":placement.as_ref().map(|state| code_placement_label(&state.mode)),
        "mirror":mirror.as_ref().map(|mirror| json!({"interval_ms":mirror.options.interval_ms,"max_bytes":mirror.options.max_bytes}))});
    if let Some(interval_ms) = code_scrub {
        // Older clients read the v1 readiness line strictly, so the coded scrub
        // interval appears only when it was requested.
        ready["code_scrub_ms"] = json!(interval_ms);
    }
    output::emit(out, &ready)?;
    out.flush().map_err(fail)?;
    server.run().map_err(fail)
}

pub fn request(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["socket", "pretty"])?;
    args.reject_extra_positionals(1)?;
    let socket = path(args)?;
    let input: Box<dyn Read> = match args.optional_arg(0) {
        None | Some("-") => Box::new(std::io::stdin()),
        Some(filename) => Box::new(std::fs::File::open(filename).map_err(fail)?),
    };
    let mut bytes = vec![];
    input
        .take(MAX_REQUEST as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() > MAX_REQUEST {
        return Err(Failure::usage("request exceeds 9 MiB"));
    }
    let request: Request =
        serde_json::from_slice(&bytes).map_err(|e| Failure::usage(e.to_string()))?;
    if matches!(request, Request::Begin { .. }) {
        return Err(Failure::usage("begin requires a persistent connection"));
    }
    let mut client = Client::connect(socket).map_err(fail)?;
    let answer = client.request(request).map_err(fail)?;
    if args.has("pretty") {
        output::emit_pretty(out, &answer)
    } else {
        output::emit(out, &answer)
    }
}

pub fn stop(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["socket"])?;
    args.reject_extra_positionals(0)?;
    let mut client = Client::connect(path(args)?).map_err(fail)?;
    client.shutdown().map_err(fail)?;
    output::emit(out, &json!({"shutdown_requested":true}))
}
