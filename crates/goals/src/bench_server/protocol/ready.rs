//! Readiness shape rules and the startup echo agreements for optional bindings.
use super::*;

pub(crate) fn tier_read_mode(text: &str) -> bool {
    matches!(text, TIER_READ_WHOLE | TIER_READ_FRAME | TIER_READ_AUTO)
}

/// The five coded placement policies an operator may report.
pub(crate) fn code_placement_mode(text: &str) -> bool {
    matches!(
        text,
        CODE_PLACEMENT_DIGEST
            | CODE_PLACEMENT_CYCLE
            | CODE_PLACEMENT_BALANCED
            | CODE_PLACEMENT_ONLINE
            | CODE_PLACEMENT_WINDOW
    )
}

/// Startup echo rule for the optional coded placement policy. An explicit
/// policy must be echoed exactly; without one a coded binding may inherit a
/// durable stored policy, while an older line may still omit the field. A
/// binding without coded groups must not report a policy at all.
pub(crate) fn accept_code_placement(
    requested: Option<&str>,
    echoed: Option<&str>,
    coded: bool,
) -> bool {
    match requested {
        Some(mode) => coded && echoed == Some(mode),
        None if coded => echoed.is_none_or(code_placement_mode),
        None => echoed.is_none(),
    }
}

/// The five labels an operator may report for sealed-frame packing.
pub(crate) fn frame_packing_mode(text: &str) -> bool {
    matches!(
        text,
        FRAME_PACKING_OFF
            | FRAME_PACKING_INDEPENDENT
            | FRAME_PACKING_TEMPORAL
            | FRAME_PACKING_PLANNED
            | FRAME_PACKING_ADAPTIVE
    )
}

/// Startup echo rule for the optional packing policy. A request that names a
/// mode must see it echoed exactly; a request without one accepts a line that
/// omits the field or reports the disabled policy, never an active one.
pub(crate) fn accept_packing(requested: Option<&str>, echoed: Option<&str>) -> bool {
    match requested {
        Some(mode) => echoed == Some(mode),
        None => echoed.is_none_or(|mode| mode == FRAME_PACKING_OFF),
    }
}

/// Startup echo rule: an explicit mode must match exactly; no request accepts
/// the operator default `whole` or an older line that omits the field.
pub(crate) fn accept_tier_read(requested: Option<&str>, echoed: Option<&str>) -> bool {
    match requested {
        Some(mode) => echoed == Some(mode),
        None => echoed.is_none_or(|mode| mode == TIER_READ_WHOLE),
    }
}

/// Startup echo rule for shared proof lookups. A shared request must see the
/// bool; an unshared request accepts a legacy line that omits the field.
pub(crate) fn accept_share_proofs(requested: bool, echoed: Option<bool>) -> bool {
    requested == echoed.unwrap_or(false)
}

/// Startup agreement for the optional protection object. An unrequested
/// mirror accepts only its absence; a requested one must be echoed exactly,
/// so an older operator that omits the field is refused rather than silent.
pub(crate) fn accept_mirror(requested: Option<&Mirror>, echoed: Option<&Mirror>) -> bool {
    match requested {
        Some(mirror) => echoed == Some(mirror),
        None => echoed.is_none(),
    }
}

/// Missing legacy fields can confirm only a disabled feature.
pub(crate) fn accept_switch(requested: bool, echoed: Option<bool>) -> bool {
    requested == echoed.unwrap_or(false)
}

/// The scrub interval an operator may report.
pub(crate) fn scrub_interval(milliseconds: u64) -> bool {
    (MIN_SCRUB_MS..=MAX_SCRUB_MS).contains(&milliseconds)
}

/// Startup echo rule for the automatic coded scrub. A request must see its
/// exact interval; a request without one accepts only an absent field, so an
/// unrequested binding can never silently start scrubbing.
pub(crate) fn accept_code_scrub(requested: Option<u64>, echoed: Option<u64>) -> bool {
    requested == echoed
}

/// The grouped extent width an operator may report.
pub(crate) fn extent_ranges(width: usize) -> bool {
    (MIN_EXTENT_RANGES..=MAX_EXTENT_RANGES).contains(&width)
}

/// The physical units one scrub wakeup may process.
pub(crate) fn scrub_batch(batch: usize) -> bool {
    (1..=MAX_SCRUB_BATCH).contains(&batch)
}

/// The parallel lanes inside one bounded wakeup.
pub(crate) fn scrub_lanes(batch: usize, lanes: usize) -> bool {
    (1..=batch.min(MAX_SCRUB_LANES)).contains(&lanes)
}

/// Startup echo rule for the optional grouped extent width. An explicit width
/// must be echoed exactly on the coded route; without one a coded binding may
/// report a durable width it inherited, and a binding without coded groups
/// must not report one at all.
pub(crate) fn accept_code_extent_ranges(
    requested: Option<usize>,
    echoed: Option<usize>,
    coded: bool,
) -> bool {
    match requested {
        Some(width) => coded && echoed == Some(width),
        None if coded => echoed.is_none_or(extent_ranges),
        None => echoed.is_none(),
    }
}

/// Startup echo rule for the batched parallel scrub. Without a scrub neither
/// field may appear. With one, the two defaults of one unit and one lane stay
/// implicit, and any larger batch or lane count is reported as an exact pair.
pub(crate) fn accept_code_scrub_workers(
    scrub: Option<u64>,
    batch: usize,
    lanes: usize,
    echoed: (Option<usize>, Option<usize>),
) -> bool {
    if scrub.is_none() {
        return echoed == (None, None) && (batch, lanes) == (1, 1);
    }
    if !scrub_batch(batch) || !scrub_lanes(batch, lanes) {
        return false;
    }
    if (batch, lanes) == (1, 1) {
        echoed == (None, None)
    } else {
        echoed == (Some(batch), Some(lanes))
    }
}

pub fn parse_ready(text: &str) -> Result<ReadyLine, GoalError> {
    let line: ReadyLine = serde_json::from_str(text)
        .map_err(|error| GoalError::Invalid(format!("readiness line is not valid: {error}")))?;
    if !line.ready || line.v != VERSION {
        return Err(GoalError::Invalid(
            "readiness line must report ready true and version 1".into(),
        ));
    }
    if let Some(tier) = &line.tier
        && !(1..=MAX_TIER_MS).contains(&tier.interval_ms)
    {
        return Err(GoalError::Invalid(
            "readiness tier interval is out of range".into(),
        ));
    }
    if let Some(mode) = &line.tier_read {
        if !tier_read_mode(mode) {
            return Err(GoalError::Invalid(
                "readiness tier_read is not whole, frame or auto".into(),
            ));
        }
        if line.tier.is_none() {
            return Err(GoalError::Invalid(
                "readiness reported tier_read without a tier binding".into(),
            ));
        }
        match mode.as_str() {
            TIER_READ_AUTO => {
                if !line
                    .tier_cache_bytes
                    .is_some_and(|n| (MIN_TIER_CACHE_BYTES..=MAX_TIER_CACHE_BYTES).contains(&n))
                {
                    return Err(GoalError::Invalid(
                        "readiness auto mode needs a bounded cache budget".into(),
                    ));
                }
            }
            _ if line.tier_cache_bytes.is_some() => {
                return Err(GoalError::Invalid(
                    "readiness reported a cache budget outside auto".into(),
                ));
            }
            _ => {}
        }
    } else if line.tier_cache_bytes.is_some() {
        return Err(GoalError::Invalid(
            "readiness reported a cache budget without a read mode".into(),
        ));
    }
    if let Some(mirror) = &line.mirror {
        if !(MIN_MIRROR_MS..=MAX_MIRROR_MS).contains(&mirror.interval_ms) || mirror.max_bytes == 0 {
            return Err(GoalError::Invalid(
                "readiness mirror interval or prefix cap is out of range".into(),
            ));
        }
        if line.tier.is_none() {
            return Err(GoalError::Invalid(
                "readiness reported a mirror without a tier binding".into(),
            ));
        }
    }
    if line.tier_pool == Some(true) && (line.tier.is_none() || line.mirror.is_some()) {
        return Err(GoalError::Invalid(
            "readiness reported a pool without a tier binding or with a mirror".into(),
        ));
    }
    if line.tier_code == Some(true) && line.tier.is_none() {
        return Err(GoalError::Invalid(
            "readiness reported coded groups without a tier binding".into(),
        ));
    }
    if line.tier_code == Some(true) && (line.tier_pool == Some(true) || line.mirror.is_some()) {
        return Err(GoalError::Invalid(
            "readiness reported coded groups with a pool or a mirror".into(),
        ));
    }
    if line.compact_frames == Some(true) && line.partition.is_none() {
        return Err(GoalError::Invalid(
            "readiness reported compact frames without partition rows".into(),
        ));
    }
    if let Some(mode) = &line.frame_packing {
        if !frame_packing_mode(mode) {
            return Err(GoalError::Invalid(
                "readiness frame_packing is not off, independent, temporal, planned or adaptive"
                    .into(),
            ));
        }
        if mode != FRAME_PACKING_OFF
            && (line.compact_frames != Some(true) || line.partition.is_none())
        {
            return Err(GoalError::Invalid(
                "readiness reported active packing without compact frames or partition rows".into(),
            ));
        }
    }
    if line.share_proofs == Some(true)
        && (line.tier.is_none()
            || !matches!(
                line.tier_read.as_deref(),
                Some(TIER_READ_FRAME | TIER_READ_AUTO)
            ))
    {
        return Err(GoalError::Invalid(
            "readiness reported shared proofs without a frame or auto read mode".into(),
        ));
    }
    if let Some(mode) = &line.code_placement {
        if !code_placement_mode(mode) {
            return Err(GoalError::Invalid(
                "readiness code_placement is not digest, cycle, balanced, online or window".into(),
            ));
        }
        if line.tier_code != Some(true) || line.tier.is_none() {
            return Err(GoalError::Invalid(
                "readiness reported a code placement without coded groups".into(),
            ));
        }
    }
    if let Some(milliseconds) = line.code_scrub_ms {
        if !scrub_interval(milliseconds) {
            return Err(GoalError::Invalid(
                "readiness code_scrub_ms is outside 1..=60000 ms".into(),
            ));
        }
        if line.tier_code != Some(true) || line.tier.is_none() {
            return Err(GoalError::Invalid(
                "readiness reported a code scrub without coded groups".into(),
            ));
        }
    }
    if let Some(width) = line.code_extent_ranges {
        if !extent_ranges(width) {
            return Err(GoalError::Invalid(
                "readiness code_extent_ranges is outside 2..=256".into(),
            ));
        }
        if line.tier_code != Some(true) || line.tier.is_none() {
            return Err(GoalError::Invalid(
                "readiness reported grouped extents without coded groups".into(),
            ));
        }
    }
    match (line.code_scrub_batch, line.code_scrub_lanes) {
        (None, None) => {}
        (Some(batch), Some(lanes)) => {
            if !scrub_batch(batch) || !scrub_lanes(batch, lanes) {
                return Err(GoalError::Invalid(
                    "readiness scrub batch or lanes are out of range".into(),
                ));
            }
            if (batch, lanes) == (1, 1) {
                return Err(GoalError::Invalid(
                    "readiness reported the implicit scrub batch and lanes".into(),
                ));
            }
            if line.code_scrub_ms.is_none() {
                return Err(GoalError::Invalid(
                    "readiness reported scrub workers without a scrub".into(),
                ));
            }
        }
        _ => {
            return Err(GoalError::Invalid(
                "readiness reported one of the two scrub worker counts".into(),
            ));
        }
    }
    Ok(line)
}

/// Startup agreement for an optional tier, read mode and cache budget. A
/// request without a read mode accepts an older line that omits both fields.
pub(crate) fn accept_readiness(
    ready: &ReadyLine,
    tier: Option<&Tier>,
    tier_read: Option<&str>,
    tier_cache_bytes: Option<usize>,
    mirror: Option<&Mirror>,
) -> bool {
    if ready.tier.as_ref() != tier
        || !accept_tier_read(tier_read, ready.tier_read.as_deref())
        || !accept_mirror(mirror, ready.mirror.as_ref())
    {
        return false;
    }
    match tier_read {
        Some(TIER_READ_AUTO) => {
            ready.tier_cache_bytes == Some(tier_cache_bytes.unwrap_or(DEFAULT_TIER_CACHE_BYTES))
        }
        _ => tier_cache_bytes.is_none() && ready.tier_cache_bytes.is_none(),
    }
}
