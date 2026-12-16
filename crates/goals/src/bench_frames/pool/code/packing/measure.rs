use super::*;
use recovery::Work;

#[derive(Serialize)]
pub(super) struct Pass {
    unavailable_mask: u8,
    points: LatencyRow,
    pub extra_frames: u64,
    pub read_bytes: u64,
    frame_bytes: u64,
    pub proof_touch_bytes: u64,
    anchor_decoded_bytes: u64,
    counters: Value,
    whole_replay_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    proofs: Option<ledger::Sample>,
}

#[derive(Serialize)]
pub(super) struct Loss {
    group: usize,
    withheld: usize,
    work: Work,
}

pub(super) fn check_flows(losses: &[Loss], links: &[[u64; 8]; 8]) -> Result<()> {
    let mut seen = [[false; 4]; 4];
    for loss in losses {
        let target = loss.group;
        let absent = loss.withheld;
        ensure(
            target != absent && !seen[target][absent],
            "duplicate repair direction",
        )?;
        seen[target][absent] = true;
        for (a, row) in links.iter().enumerate() {
            for (b, &n) in row.iter().enumerate() {
                let expected = if b / 2 == target && a / 2 != absent {
                    n
                } else {
                    0
                };
                ensure(
                    loss.work.source_to_target[a][b] == expected,
                    "rebuilt flow disagrees with slot assignment",
                )?;
            }
        }
    }
    ensure(losses.len() == 12, "missing ordered replacement")
}

pub(super) fn exercise(
    t: &Trial<'_>,
    history: &History,
    page: usize,
    shared: Option<bool>,
) -> Result<(Vec<Pass>, Vec<Loss>)> {
    with_control(t, history, page, shared, |_, _| Ok(()))
}

pub(super) fn with_control(
    t: &Trial<'_>,
    history: &History,
    page: usize,
    shared: Option<bool>,
    mut after: impl FnMut(usize, usize) -> Result<()>,
) -> Result<(Vec<Pass>, Vec<Loss>)> {
    let read = |mask| with_missing(t, mask, || lookup(t, history, mask, shared));
    let mut passes = vec![read(0)?];
    for mask in model::outages() {
        passes.push(read(mask)?);
    }
    let mut repairs = Vec::new();
    for group in 0..4 {
        for withheld in (0..4).filter(|&n| n != group) {
            repairs.push(rebuild(t, group, withheld, page)?);
            after(group, withheld)?;
        }
    }
    passes.push(read(0)?);
    Ok((passes, repairs))
}

pub(super) fn unchanged(t: &Trial<'_>) -> Result<()> {
    let current = if t.inv.extent_counts.is_empty() {
        inventory::inspect_window(
            t.pool,
            t.id,
            t.case.plan.total_commits(),
            t.inv.code_mode.as_deref().unwrap_or("digest"),
            &t.inv.widths,
        )?
    } else {
        inventory::inspect_extents(
            t.pool,
            t.id,
            t.case.plan.total_commits(),
            t.inv.code_mode.as_deref().unwrap_or("digest"),
            &t.inv.widths,
            &t.inv.extent_counts,
            &inventory::extents::originals(t.inv),
        )?
    };
    ensure(
        current.manifest_sha256 == t.inv.manifest_sha256
            && current.frames == t.inv.frames
            && current.sizes == t.inv.sizes
            && current.code_slots == t.inv.code_slots,
        "coded inventory changed",
    )
}

pub(super) fn with_missing<T>(
    t: &Trial<'_>,
    mask: u8,
    run: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let mut hidden = Vec::new();
    let result = (|| {
        for i in 0..8 {
            if mask & (1 << i) != 0 {
                let absent = t.pool.join(format!("hidden-{i}"));
                fs::rename(t.slot(i), &absent)?;
                hidden.push((i, absent));
            }
        }
        run()
    })();
    for (i, dir) in hidden {
        fs::rename(dir, t.slot(i))?;
    }
    result
}

pub(super) fn rebuild(t: &Trial<'_>, group: usize, withheld: usize, page: usize) -> Result<Loss> {
    unchanged(t)?;
    remove_group(t, group)?;
    let work = with_missing(t, 3 << (2 * withheld), || {
        t.repair_code(group, withheld, page)
    })?;
    unchanged(t)?;
    let h = share(t.items);
    ensure(
        work.read_bytes == 2 * h
            && work.written_bytes == h
            && work.readback_bytes == h
            && work.source_to_target.iter().flatten().sum::<u64>() == work.read_bytes,
        "repair omitted a helper or target charge",
    )?;
    Ok(Loss {
        group,
        withheld,
        work,
    })
}

pub(super) fn remove_group(t: &Trial<'_>, group: usize) -> Result<()> {
    if !t.inv.extent_counts.is_empty() {
        for unit in inventory::extents::groups(t.inv)? {
            for slot in 2 * group..2 * group + 2 {
                if unit.lengths[slot] > 0 {
                    fs::remove_file(t.slot(slot).join(&unit.name))?;
                }
            }
        }
        return Ok(());
    }
    for item in t.items {
        let dst = roles(item)
            .into_iter()
            .find(|s| s / 2 == group)
            .expect("group");
        fs::remove_file(t.slot(dst).join(name(item)))?;
    }
    Ok(())
}

pub(super) fn bind(
    t: &Trial<'_>,
    tag: &str,
    shared: Option<bool>,
) -> Result<(Service, Connection)> {
    let case = t.case;
    let options = ServiceOptions {
        max_clients: 4,
        serial: false,
        group_size: 1,
        maintenance: None,
        partition: None,
        tier: Some((
            t.pool.to_path_buf(),
            Tier {
                interval_ms: 25,
                paused: true,
            },
        )),
        tier_read: Some("frame".into()),
        tier_cache_bytes: None,
    };
    let socket = case.sockets.socket(tag)?;
    let log = case.dir.join(format!("{tag}.log"));
    let server = if let Some(shared) = shared {
        Service::start_proofs(
            case.bin.path(),
            t.catalog,
            &socket,
            options,
            ProofBinding {
                route: "code",
                packing: None,
                shared,
            },
            &log,
            case.deadline,
        )?
    } else {
        Service::start_code(
            case.bin.path(),
            t.catalog,
            &socket,
            options,
            false,
            &log,
            case.deadline,
        )?
    };
    let mut c = Connection::connect(server.socket(), case.deadline)?;
    if let Some(mode @ ("balanced" | "cycle" | "online" | "window")) = t.inv.code_mode.as_deref() {
        ensure(
            server.ready().code_placement.as_deref() == Some(mode),
            "rebind did not inherit coded placement",
        )?;
    }
    if let Some(shared) = shared {
        ensure(
            server.ready().share_proofs == Some(shared),
            "proof mode not echoed on reopen",
        )?;
        ledger::Bill::default().verify(
            &c.tier_proofs()?,
            t.id,
            case.plan.total_commits() as u64,
            t.inv.transactions,
            shared,
        )?;
    }
    Ok((server, c))
}

pub(super) fn lookup(
    t: &Trial<'_>,
    history: &History,
    mask: u8,
    shared: Option<bool>,
) -> Result<Pass> {
    let case = t.case;
    let inv = t.inv;
    let (mut server, mut c) = bind(t, &format!("points-{mask}"), shared)?;
    let rebound = c.packing()?;
    let packed = inv.frames.iter().any(|f| f.codec >= 3);
    ensure(
        rebound
            == json!({"store_id":t.id,"head":history.writes.len(),"through":inv.transactions,
        "mode":"off","packed_layout":packed,"batches":0,"transactions":0,"independent":0,
        "temporal":0,"unchanged":0,"input_bytes":0,"output_bytes":0,"saved_bytes":0,"anchor_bytes":0}),
        "restart lost a durable packing decision or retained counters",
    )?;
    let expected = reads::schedule(t.items, inv, mask)?;
    let mut proof = Vec::new();
    for range in t.items {
        let width = range.end - proof.len() as u64;
        let extra = if inv.extent_counts.is_empty() { 0 } else { 76 };
        proof.resize(range.end as usize, 116 + 36 * width + extra);
    }
    let mut seen = Status::parse(c.tier_reads()?)?;
    ensure(
        seen.through == inv.transactions && seen.frame_reads == 0 && seen.whole_reads == 0,
        "expected a cold frame-proof binding",
    )?;
    let mut elapsed = Vec::new();
    let mut bill = ledger::Bill::default();
    let mut anchor_decoded_bytes = 0;
    let mut extra_frames = 0;
    let mut by_slot = [0u64; 8];
    let mut missing = 0u64;
    for i in (0..inv.frames.len()).rev() {
        elapsed.push(history.point(&mut c, t.id, i)?);
        bill.add(inv, i, proof[i], 1);
        let anchor = inv.frames[i].anchor.map(|p| p as usize - 1);
        if let Some(base) = anchor {
            extra_frames += 1;
            anchor_decoded_bytes += u64::from(inv.frames[base].decoded);
        }
        let mut total = 0;
        for index in [Some(i), anchor].into_iter().flatten() {
            let r = &expected[index];
            missing += r.missing as u64;
            total += r.length;
            let bytes = (r.offset + r.length).div_ceil(2) - r.offset / 2;
            for s in r.slots {
                by_slot[s] += bytes;
            }
        }
        let next = Status::parse(c.tier_reads()?)?;
        check_delta(&seen, &next, (1 + u64::from(anchor.is_some()), total, 0, 0))?;
        seen = next;
    }
    let counters = c.tier_code()?;
    let read_bytes = by_slot.iter().sum::<u64>();
    let reads = inv.transactions + extra_frames;
    ensure(
        counters
            == json!({"store_id":t.id,"head":history.writes.len(),"external_through":inv.transactions,
        "external_ranges":inv.ranges,"external_bytes":inv.object_bytes,"enabled":true,"available_mask":!mask,
        "shards":4,"shard_reads":2*reads,"missing":missing,"invalid_lengths":0,"pair_checks":reads,
        "pair_rejections":0,"verified_reads":reads,"read_bytes":read_bytes,"slot_read_bytes":by_slot,
        "created":0,"reused":0,"written_bytes":0,"readback_bytes":0}),
        "coded points did not charge exactly the selected spans and their anchors",
    )?;
    let proofs = if let Some(shared) = shared {
        let counters = c.tier_proofs()?;
        bill.verify(
            &counters,
            t.id,
            history.writes.len() as u64,
            inv.transactions,
            shared,
        )?;
        Some(ledger::Sample { shared, counters })
    } else {
        None
    };
    let proof_touch_bytes = bill.charged(shared.unwrap_or(false));
    let index = inv.frames.iter().position(|f| f.codec == 4).unwrap_or(0);
    let receipt = c.commit(&history.writes[index])?;
    ensure(
        receipt.store_id == t.id && receipt.sequence == index as u64 + 1 && receipt.events == 1,
        "historical retry changed",
    )?;
    history.verify(&mut c, t.id)?;
    if let Some(shared) = shared {
        bill.add(inv, index, proof[index], 1);
        bill.verify(
            &c.tier_proofs()?,
            t.id,
            history.writes.len() as u64,
            inv.transactions,
            shared,
        )?;
    }
    let replay = Status::parse(c.tier_reads()?)?;
    ensure(
        replay.whole_bytes >= 2 * inv.object_bytes
            && replay.frame_reads == seen.frame_reads + 1 + u64::from(inv.frames[index].codec == 4),
        "retry or replay bypassed verification",
    )?;
    case.stop(&mut server, &mut c)?;
    Ok(Pass {
        proofs,
        unavailable_mask: mask,
        points: summarize("point", &elapsed),
        extra_frames,
        read_bytes,
        frame_bytes: seen.frame_bytes,
        proof_touch_bytes,
        anchor_decoded_bytes,
        counters,
        whole_replay_bytes: replay.whole_bytes,
    })
}

pub(super) fn price(
    t: &Trial<'_>,
    hot: u64,
    passes: &[Pass],
    losses: &[Loss],
    budget: &limits::Budget,
    weighted: Option<(u64, u64)>,
) -> Result<(Vec<Value>, Value)> {
    let logical = t.inv.transactions * t.case.plan.payload_bytes as u64;
    assess(
        t,
        hot,
        passes,
        losses,
        budget,
        Volume {
            logical,
            weighted,
            marker_walk: 0,
            marker_updates: 0,
            audit_extra: 0,
        },
    )
}

pub(super) struct Volume {
    pub logical: u64,
    pub weighted: Option<(u64, u64)>,
    pub marker_walk: u64,
    pub marker_updates: u64,
    pub audit_extra: u64,
}

pub(super) fn assess(
    t: &Trial<'_>,
    hot: u64,
    passes: &[Pass],
    losses: &[Loss],
    budget: &limits::Budget,
    volume: Volume,
) -> Result<(Vec<Value>, Value)> {
    ensure(
        passes.len() == 8 && losses.len() == 12,
        "incomplete pack experiment",
    )?;
    let pass = &passes[0];
    ensure(
        passes.iter().all(|p| {
            p.read_bytes == pass.read_bytes && p.proof_touch_bytes == pass.proof_touch_bytes
        }),
        "paired loss changed point costs",
    )?;
    let logical = volume.logical;
    let (point, point_payload) = volume
        .weighted
        .unwrap_or((pass.read_bytes + pass.proof_touch_bytes, logical));
    ensure(
        point > 0 && point_payload > 0 && logical > 0,
        "empty point mix",
    )?;
    let scale = |traffic: u64, n: u64| {
        (u128::from(traffic) * u128::from(n)).div_ceil(logical.into()) as u64
    };
    let records = (if t.inv.extent_counts.is_empty() {
        116
    } else {
        192
    }) * t.inv.ranges
        + 36 * t.inv.transactions;
    let catalog = records + volume.marker_walk;
    let h = share(t.items);
    let work: Vec<_> = losses.iter().map(|l| &l.work).collect();
    let bill = limits::Bill {
        payload: logical,
        retention: 4 * h,
        catalog,
        audit_extra: volume.audit_extra,
        movement: 2 * hot + 2 * t.inv.object_bytes + 8 * h + records + volume.marker_updates,
        scan: 2 * h + catalog,
        point,
        point_payload,
        peak: *work
            .iter()
            .flat_map(|w| w.source_to_target.iter().flatten())
            .max()
            .expect("ordered repair flows"),
    };
    let costs = budget::Prices {
        logical,
        retained: bill.retention,
        catalog,
        movement: scale(100_000_000, bill.movement),
        scans: scale(64_000_000, bill.scan),
        points: (200_000_000u128 * u128::from(bill.point)).div_ceil(bill.point_payload.into())
            as u64,
    };
    let prices = [2, 10, 50]
        .into_iter()
        .map(|pb| costs.row(&work, pb))
        .collect();
    Ok((prices, budget.assess(&bill)?))
}
