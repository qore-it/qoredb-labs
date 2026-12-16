//! The one recorded observation of the two mask modes on the sealed fixture.
use super::layout::{Layout, Mode};
use super::report::{Mask, Window};
use super::{
    CONFLICTS, REFUSALS, STATUSES, ensure, expected_layout, expected_window, invalid, schedule,
    widths,
};
use crate::bench_server::frame_inventory::window::Plan;
use crate::check_store::placement::{self, Object, Policy, RANGES, Reported, model};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The groups the degraded probe withholds, leaving four surviving slots.
const LOST_GROUPS: [usize; 2] = [1, 3];
/// The surviving slot mask of four enabled slots.
const AVAILABLE: u8 = 0x33;

/// One bounded observation of the two mask policies over the shared sealed
/// sixteen-range history.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    /// The sealed fixture's lengths and digests, in zero-based range order.
    pub objects: Vec<Object>,
    pub online_widths: Vec<u8>,
    pub window_widths: Vec<u8>,
    pub online: Window,
    pub window: Window,
    pub online_layout: Layout,
    pub window_layout: Layout,
    pub online_checked: [u64; 4],
    pub window_checked: [u64; 4],
    pub replay_bytes: [u64; 2],
    /// A legacy cycle binding on the same objects: thirteen fields, 108 B.
    pub cycle: Reported,
    pub cycle_window: Window,
    /// The window store rebound with the flag, then without one.
    pub restarted: Window,
    pub continued: Window,
    pub degraded: Window,
    pub donor_bytes: [u64; model::MEMBERS],
    pub available_mask: u8,
    pub recovered_head: u64,
    pub recovered_external_ranges: u64,
    pub recovered_answers: u64,
    pub online_names: u64,
    pub online_files: u64,
    pub online_bytes: u64,
    pub window_names: u64,
    pub window_files: u64,
    pub window_bytes: u64,
    pub answers: u64,
    pub statuses: u64,
    pub refusals: u64,
    pub conflicts: u64,
}

/// The exact `code_window` reply of a legacy binding that counts nothing.
pub(crate) fn legacy_window(mode: &str, store: [u8; 16]) -> Window {
    Window {
        store_id: store,
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        mode: mode.into(),
        limit: 0,
        decisions: 0,
        visible_ranges: 0,
        preview_ranges: 0,
        preview_bytes: 0,
        max_visible: 0,
        max_backlog: 0,
        edits: 0,
        planning_us: 0,
        max_planning_us: 0,
        last_visible: 0,
        last_mask: Mask(None),
    }
}

/// The mask row and odd count implied by one mask per object, without the engine.
pub(crate) fn charges(
    objects: &[Object],
    masks: &[u8],
) -> Result<([u64; super::MASK_ROWS], u64), GoalError> {
    ensure(
        objects.len() == masks.len(),
        "the schedule does not name one mask per routed object",
    )?;
    let mut loads = [0u64; super::MASK_ROWS];
    let mut odd = 0u64;
    for (object, mask) in objects.iter().zip(masks) {
        ensure(
            usize::from(*mask) < super::MASK_ROWS,
            "a mask is not a nibble",
        )?;
        let row = &mut loads[usize::from(*mask)];
        *row = row
            .checked_add(object.piece())
            .ok_or_else(|| invalid("a mask row total overflowed"))?;
        odd = odd
            .checked_add(u64::from(object.odd()))
            .ok_or_else(|| invalid("the odd-length count overflowed"))?;
    }
    Ok((loads, odd))
}

/// One schedule and the mask layout it implies.
fn agrees(plan: &Plan, layout: &Layout) -> Result<(), GoalError> {
    let own_peak = plan.links.into_iter().flatten().max().unwrap_or(0);
    ensure(
        own_peak == plan.peak,
        "the schedule's own busiest link disagrees with its matrix",
    )?;
    ensure(
        layout.mask_bytes == plan.loads
            && layout.odd_ranges == plan.odd
            && layout.slot_bytes == plan.slot_bytes
            && layout.slots()? == plan.slot_bytes
            && layout.peak()? == plan.peak
            && layout.peak_link_bytes == plan.peak,
        "the mask row, slot totals or busiest link disagree with the schedule",
    )?;
    let derived = layout.links()?;
    let mut transposed = [[0u64; model::MEMBERS]; model::MEMBERS];
    for (low, row) in derived.iter().enumerate() {
        for (high, value) in row.iter().enumerate() {
            transposed[high][low] = *value;
        }
    }
    ensure(
        plan.links == derived || plan.links == transposed,
        "the schedule's repair links disagree with the mask row",
    )
}

/// The exact reply and layout of one counted masked binding.
fn expected(
    mode: Mode,
    objects: &[Object],
    store: [u8; 16],
) -> Result<(Plan, Window, Layout), GoalError> {
    let plan = schedule(mode, objects)?;
    let (loads, odd) = charges(objects, &plan.masks)?;
    ensure(
        loads == plan.loads && odd == plan.odd,
        "the schedule's mask totals disagree with its own masks",
    )?;
    let layout = expected_layout(mode, &plan, objects, store, true)?;
    agrees(&plan, &layout)?;
    let reply = expected_window(mode, &plan, objects, store, true)?;
    Ok((plan, reply, layout))
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(
            !passed,
            "the code-window audit passed without its observation",
        );
    };
    ensure(
        passed,
        "a failed window audit still recorded a passing observation",
    )?;
    let store = o.online.store_id;
    ensure(
        o.objects.len() as u64 == RANGES
            && o.objects == placement::seed::objects(store)?
            && o.online_widths == widths(Mode::Online, RANGES)
            && o.window_widths == widths(Mode::Window, RANGES),
        "the sealed lengths, hashes or observed window widths do not replay",
    )?;
    let (online_plan, online, online_layout) =
        expected(Mode::Online, &o.objects, store).map_err(|error| {
            invalid(&format!(
                "the online schedule failed its own replay: {error}"
            ))
        })?;
    let (window_plan, window, window_layout) = expected(Mode::Window, &o.objects, store)?;
    ensure(
        o.online_checked == [4, 8, 12, 16]
            && o.window_checked == [0, 0, 4, 16]
            && o.replay_bytes == [76 * RANGES; 2],
        "the paged assignment replay did not check every locator exactly once",
    )?;
    ensure(
        window_plan.masks.len() == o.objects.len() && online_plan.masks.len() == o.objects.len(),
        "a schedule does not cover every sealed range",
    )?;
    for (label, reply, layout) in [
        ("online", &o.online, &o.online_layout),
        ("window", &o.window, &o.window_layout),
        ("restarted", &o.restarted, &o.window_layout),
        ("continued", &o.continued, &o.window_layout),
        ("degraded", &o.degraded, &o.window_layout),
        ("legacy", &o.cycle_window, &o.window_layout),
    ] {
        reply.bound(store, RANGES)?;
        reply.check()?;
        ensure(
            layout.store_id == store,
            &format!("the {label} layout names another store"),
        )?;
    }
    for label in ["online", "window"] {
        let reply = if label == "online" {
            &o.online
        } else {
            &o.window
        };
        ensure(
            reply.counted(),
            &format!("the {label} bind did not count its decisions"),
        )?;
    }
    ensure(
        o.online.same_counters(&online) && o.online_layout == online_layout,
        "the online reply disagrees with its independent schedule",
    )?;
    ensure(
        o.window.same_counters(&window) && o.window_layout == window_layout,
        "the window reply disagrees with its independent schedule",
    )?;
    ensure(
        o.online_layout.mode == Mode::Online && o.window_layout.mode == Mode::Window,
        "a masked layout reports the other policy",
    )?;
    ensure(
        o.cycle == placement::expected(Policy::Cycle, store, RANGES, &o.objects, true)?
            && o.cycle_window == legacy_window(Policy::Cycle.label(), store),
        "a legacy cycle binding reported mask work or another marker",
    )?;
    let reset = expected_window(Mode::Window, &window_plan, &o.objects, store, false)?;
    ensure(
        o.restarted.same_counters(&reset)
            && o.continued.same_counters(&reset)
            && o.degraded.same_counters(&reset)
            && !o.restarted.counted()
            && !o.continued.counted()
            && !o.degraded.counted()
            && o.restarted.last_mask == Mask(None)
            && o.continued.last_mask == Mask(None)
            && o.degraded.last_mask == Mask(None),
        "a rebound or degraded window did not reset its counters",
    )?;
    let mut donors = o.window_layout.slot_bytes;
    for (slot, value) in donors.iter_mut().enumerate() {
        if LOST_GROUPS.contains(&(slot / 2)) {
            *value = 0;
        }
    }
    ensure(
        o.donor_bytes == donors && o.available_mask == AVAILABLE,
        "the degraded read did not use exactly the surviving assigned pair",
    )?;
    let halves = model::halves(&o.objects)?;
    ensure(
        o.online_names == RANGES
            && o.window_names == RANGES
            && o.online_files == 4 * RANGES
            && o.window_files == 4 * RANGES
            && o.online_bytes == 4 * halves
            && o.window_bytes == 4 * halves,
        "the two modes disagree on object names or role bytes",
    )?;
    ensure(
        o.online.external_through == RANGES
            && o.window.external_through == RANGES
            && o.online_layout.external_bytes == o.window_layout.external_bytes,
        "the two modes routed a different prefix or byte total",
    )?;
    ensure(
        o.answers == RANGES
            && o.recovered_answers == RANGES
            && o.recovered_head == RANGES
            && o.recovered_external_ranges == 0
            && o.statuses == STATUSES
            && o.refusals == REFUSALS
            && o.conflicts == CONFLICTS,
        "the window probe counts disagree",
    )
}

/// Strict replay of recorded evidence for `--against` and the dashboard.
pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    let audit = passed("window.audit");
    let Some(observation) = observation else {
        return ensure(
            !audit,
            "the window audit passed without its recorded observation",
        );
    };
    validate(true, Some(observation))?;
    ensure(
        audit
            && super::super::runner::service::WINDOW_CHECKS
                .iter()
                .all(|id| passed(id)),
        "code window evidence disagrees with its checks",
    )
}

/// A deterministic sample: the sealed sixteen-range history of the v20 fixture.
#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    let store = [0x5au8; 16];
    let objects = placement::seed::objects(store).expect("fixture objects");
    let (_, online, online_layout) = expected(Mode::Online, &objects, store).expect("online");
    let (plan, window, window_layout) = expected(Mode::Window, &objects, store).expect("window");
    let mut donors = window_layout.slot_bytes;
    for (slot, value) in donors.iter_mut().enumerate() {
        if LOST_GROUPS.contains(&(slot / 2)) {
            *value = 0;
        }
    }
    let reset = expected_window(Mode::Window, &plan, &objects, store, false).expect("reset");
    Observation {
        online_widths: widths(Mode::Online, RANGES),
        window_widths: widths(Mode::Window, RANGES),
        online,
        window,
        online_layout,
        window_layout,
        online_checked: [4, 8, 12, 16],
        window_checked: [0, 0, 4, 16],
        replay_bytes: [76 * RANGES; 2],
        cycle: placement::expected(Policy::Cycle, store, RANGES, &objects, true).expect("cycle"),
        cycle_window: legacy_window(Policy::Cycle.label(), store),
        restarted: reset.clone(),
        continued: reset.clone(),
        degraded: reset,
        donor_bytes: donors,
        available_mask: AVAILABLE,
        recovered_head: RANGES,
        recovered_external_ranges: 0,
        recovered_answers: RANGES,
        online_names: RANGES,
        online_files: 4 * RANGES,
        online_bytes: 4 * model::halves(&objects).expect("halves"),
        window_names: RANGES,
        window_files: 4 * RANGES,
        window_bytes: 4 * model::halves(&objects).expect("halves"),
        answers: RANGES,
        statuses: STATUSES,
        refusals: REFUSALS,
        conflicts: CONFLICTS,
        objects,
    }
}
