//! Both mask horizons on the sealed history: the reply, the fourteen-field
//! layout, the physical slot map and the answers.
use super::*;

/// One routed masked binding and its physical evidence.
pub(super) struct Placed {
    pub root: String,
    pub dir: String,
    pub reply: Window,
    pub layout: Layout,
    pub names: u64,
    pub files: u64,
    pub bytes: u64,
    pub answered: u64,
    pub statuses: u64,
    pub plan: Plan,
    pub checked: [u64; 4],
    pub replay_bytes: u64,
}

fn replay(peer: &mut Peer, mode: Mode, id: [u8; 16]) -> Result<([u64; 4], u64)> {
    use serde_json::json;
    let before = peer.tier_code()?;
    let mut pages = [0; 4];
    let mut bytes = 0;
    let widths = widths(mode, RANGES);
    for (i, count) in pages.iter_mut().enumerate() {
        let after = i * 4;
        let end = after + 4;
        let page = peer.rpc(json!({"op":"code_replay","after":after,"ranges":4}))?;
        let checked = widths[..end]
            .iter()
            .enumerate()
            .take_while(|&(at, &n)| at + usize::from(n) <= end)
            .count();
        let expected = json!({"store_id":id,"mode":mode.label(),"external_through":RANGES,"external_ranges":RANGES,
            "after":after,"through":end,"ranges":4,"checked_ranges":checked,"pending_ranges":end-checked,
            "record_bytes":4*76,"lookahead_ranges":0,"lookahead_bytes":0,"next":(end<16).then_some(end)});
        ensure(
            page == expected,
            "paged code replay did not follow the measured prefix",
        )?;
        *count = page["checked_ranges"].as_u64().expect("checked count");
        bytes += page["record_bytes"].as_u64().expect("checked bytes");
    }
    ensure(
        before == peer.tier_code()?,
        "catalog replay touched coded shards",
    )?;
    Ok((pages, bytes))
}

pub(super) fn online(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Placed> {
    place(run, f, control, Mode::Online, "window-online")
}

pub(super) fn window(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Placed> {
    place(run, f, control, Mode::Window, "window-window")
}

/// The first documented field on which two replies disagree, for diagnostics.
fn first_difference<T: serde::Serialize>(got: &T, want: &T, names: &[&str]) -> Result<String> {
    let got = serde_json::to_value(got)?;
    let want = serde_json::to_value(want)?;
    for name in names {
        if got.get(*name) != want.get(*name) {
            let shown = |value: Option<&serde_json::Value>| match value {
                Some(value) => value.to_string(),
                None => "?".into(),
            };
            return Ok(format!(
                "{name}: {} != {}",
                shown(got.get(*name)),
                shown(want.get(*name))
            ));
        }
    }
    Ok("another field".into())
}

const WINDOW_FIELDS: &[&str] = &[
    "mode",
    "limit",
    "decisions",
    "visible_ranges",
    "preview_ranges",
    "preview_bytes",
    "max_visible",
    "max_backlog",
    "edits",
    "last_visible",
    "last_mask",
    "external_through",
    "external_ranges",
    "head",
];

const LAYOUT_FIELDS: &[&str] = &[
    "mode",
    "durable",
    "marker_bytes",
    "external_through",
    "external_ranges",
    "external_bytes",
    "odd_ranges",
    "bucket_bytes",
    "mask_bytes",
    "slot_bytes",
    "peak_link_bytes",
];

fn place(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    mode: Mode,
    name: &str,
) -> Result<Placed> {
    let root = f.copy(run, &format!("{name}-store"))?;
    let dir = slots(run, name)?;
    let log = format!("{name}.log");
    let server = host(
        run,
        &root,
        f,
        &dir,
        &Launch::policy(policy()).with(mode.label()),
        &log,
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(mode.label())
            && server.ready().tier_code == Some(true),
        "readiness did not echo the requested mask policy",
    )?;
    let mut peer = server.connect()?;
    tools::wait_layout(&mut peer, f.store, RANGES)?;
    let reply = tools::reply(&mut peer, f.store, RANGES)?;
    let layout = tools::layout(&mut peer, f.store)?;
    let (checked, replay_bytes) = replay(&mut peer, mode, f.store)?;
    let answered = answers(&mut peer, f)?;
    server.finish(run)?;

    let plan = schedule(mode, &control.objects)?;
    let expected = expected_window(mode, &plan, &control.objects, f.store, true)?;
    reply.check()?;
    ensure(
        reply.same_counters(&expected),
        &format!(
            "the {} reply disagrees with its independent schedule ({})",
            mode.label(),
            first_difference(&reply, &expected, WINDOW_FIELDS)?
        ),
    )?;
    let want = expected_layout(mode, &plan, &control.objects, f.store, true)?;
    layout.check()?;
    ensure(
        layout == want,
        &format!(
            "the {} layout disagrees with its independent schedule ({})",
            mode.label(),
            first_difference(&layout, &want, LAYOUT_FIELDS)?
        ),
    )?;
    let inventory = tools::inspect(mode, &dir, f.store, &widths(mode, RANGES))?;
    ensure(
        inventory.manifest_sha256 == control.manifest
            && inventory.object_bytes == control.object_bytes
            && inventory.transactions == RANGES
            && inventory.ranges == RANGES
            && inventory.widths == widths(mode, RANGES)
            && inventory.code_mode.as_deref() == Some(mode.label()),
        "the independent window replay found another object set, mode or width",
    )?;
    ensure(
        inventory.code_slots == tools::role_slots(&plan.masks, &control.objects),
        "a shard sits outside the mask the schedule chose for its own range",
    )?;
    let verified = tools::verify(mode, &plan.masks, &control.objects, &dir, &control.dir)?;
    ensure(
        verified.names == RANGES
            && verified.files == 4 * RANGES
            && verified.bytes == 4 * model::halves(&control.objects)?
            && answered == RANGES,
        "the window shard bytes or answered points disagree",
    )?;
    let status = tools::offline(run, &root, &dir)?;
    ensure(
        status == layout,
        "offline code-layout status disagrees with the service reply",
    )?;
    Ok(Placed {
        checked,
        replay_bytes,
        root,
        dir,
        reply,
        layout,
        names: verified.names,
        files: verified.files,
        bytes: verified.bytes,
        answered,
        statuses: 1,
        plan,
    })
}

/// Each mask row is its own schedule's; the fourteenth key is the masked modes'.
pub(super) fn agree(
    online: &Placed,
    windowed: &Placed,
    legacy: &super::legacy::Legacy,
    objects: &[Object],
) -> Result<()> {
    for (mode, placed) in [(Mode::Online, online), (Mode::Window, windowed)] {
        let plan = schedule(mode, objects)?;
        let layout = expected_layout(mode, &plan, objects, placed.reply.store_id, true)?;
        ensure(
            placed.plan.masks == plan.masks
                && placed.layout.mask_bytes == plan.loads
                && layout.mask_bytes == plan.loads
                && placed.layout.bucket_bytes == layout.bucket_bytes
                && placed.layout.slot_bytes == layout.slot_bytes
                && placed.layout.peak_link_bytes == plan.peak,
            &format!("the {} mask row is not its schedule's totals", mode.label()),
        )?;
        let masked = serde_json::to_value(placed.layout)?;
        let legacy_value = serde_json::to_value(legacy.report)?;
        ensure(
            legacy_value.as_object().map(serde_json::Map::len) == Some(LEGACY_FIELDS)
                && masked.as_object().map(serde_json::Map::len) == Some(FIELDS)
                && Reported::parse(masked).is_err()
                && Layout::parse(legacy_value).is_err(),
            "a masked and a legacy reply are interchangeable",
        )?;
    }
    Ok(())
}

/// The same names, four role files and the same shard bytes in both modes.
pub(super) fn names(online: &Placed, windowed: &Placed, objects: &[Object]) -> Result<u64> {
    ensure(
        objects.len() as u64 == RANGES
            && online.names == windowed.names
            && online.files == windowed.files
            && online.bytes == windowed.bytes
            && online.bytes == 4 * model::halves(objects)?
            && online.reply.external_through == windowed.reply.external_through
            && online.layout.external_bytes == windowed.layout.external_bytes
            && online.layout.odd_ranges == windowed.layout.odd_ranges
            && online.layout.external_ranges == windowed.layout.external_ranges,
        "the two modes differ in names, files, shard bytes or routed objects",
    )?;
    Ok(online.names)
}
