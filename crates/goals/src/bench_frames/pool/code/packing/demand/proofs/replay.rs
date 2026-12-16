use super::*;

#[derive(Serialize)]
pub(super) struct Sweep {
    pub mode: &'static str,
    pub points: LatencyRow,
    pub cpu_ticks: Option<u64>,
    pub media: Value,
    high_water_kib: Option<u64>,
    elapsed_us: u64,
    proofs: ledger::Sample,
    manifest_sha256: String,
}

pub(super) fn run(
    study: &Study<'_>,
    t: &Trial<'_>,
    arm: &Arm,
    checked: &oracle::Evidence,
    shared: bool,
) -> Result<Sweep> {
    let tag = format!("sweep-{}", label(arm.mode, shared));
    let (mut server, mut c) = measure::bind(t, &tag, Some(shared))?;
    let reads = reads::schedule(t.items, t.inv, 0)?;
    let mut by_slot = [0u64; 8];
    let mut probes = Vec::new();
    let mut bill = ledger::Bill::default();
    for (r, round) in study.trace.rounds.iter().enumerate() {
        for (j, &n) in round.after.iter().enumerate() {
            let i = r * WIDTH + j;
            let count = u64::from(n) * study.sweeps as u64;
            bill.add(t.inv, i, oracle::PROOF, count);
            probes.extend(std::iter::repeat_n(i, n as usize));
            let anchor = t.inv.frames[i].anchor.map(|p| p as usize - 1);
            for index in [Some(i), anchor].into_iter().flatten() {
                let item = &reads[index];
                for slot in item.slots {
                    by_slot[slot] +=
                        count * ((item.offset + item.length).div_ceil(2) - item.offset / 2);
                }
            }
        }
    }
    let mut times = Vec::with_capacity(bill.points as usize);
    let start = live::cpu(server.pid());
    let tick = Instant::now();
    for _ in 0..study.sweeps {
        for i in &probes {
            times.push(study.history.point(&mut c, t.id, *i)?);
        }
    }
    let elapsed_us = micros(tick);
    let cpu_ticks = start.and_then(|n| live::cpu(server.pid())?.checked_sub(n));
    let high_water_kib = live::high_water(server.pid());
    let counters = c.tier_proofs()?;
    let head = t.case.plan.total_commits() as u64;
    bill.verify(&counters, t.id, head, t.inv.transactions, shared)?;
    let media = c.tier_code()?;
    let passes = study.sweeps as u64;
    let n = checked.held_out_frames * passes;
    let frames = Status::parse(c.tier_reads()?)?;
    ensure(
        bill.points == times.len() as u64
            && bill.charged(shared) == checked.held_out_proof_bytes * passes
            && frames.frame_reads == n
            && frames.frame_bytes == bill.selected + bill.parent
            && frames.whole_reads == 0
            && frames.whole_bytes == 0
            && frames.backfill_bytes == 0
            && media
                == json!({"store_id":t.id,"head":head,"external_through":t.inv.transactions,
        "external_ranges":t.inv.ranges,"external_bytes":t.inv.object_bytes,"enabled":true,
        "available_mask":255,"shards":4,"shard_reads":2*n,"missing":0,"invalid_lengths":0,
        "pair_checks":n,"pair_rejections":0,"verified_reads":n,"read_bytes":checked.held_out_tier_bytes*passes,
        "slot_read_bytes":by_slot,"created":0,"reused":0,"written_bytes":0,"readback_bytes":0}),
        "replayed frames did not charge the exact held-out mix",
    )?;
    study.history.verify(&mut c, t.id)?;
    ensure(
        c.tier_proofs()? == counters,
        "full replay charged a sparse proof",
    )?;
    study.case.stop(&mut server, &mut c)?;
    let current = inventory::inspect_code(t.pool, t.id, head as usize)?;
    ensure(
        current.manifest_sha256 == t.inv.manifest_sha256 && current.frames == t.inv.frames,
        "replay changed the repaired placement",
    )?;
    Ok(Sweep {
        mode: arm.mode,
        points: summarize("replay", &times),
        cpu_ticks,
        high_water_kib,
        elapsed_us,
        proofs: ledger::Sample { shared, counters },
        media,
        manifest_sha256: current.manifest_sha256,
    })
}
