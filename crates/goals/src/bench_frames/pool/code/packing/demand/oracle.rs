//! Exhaust the four possible links in each six-position range.
use super::*;
use std::cmp::Reverse;

pub(super) const PROOF: u64 = 116 + 36 * WIDTH as u64;

#[derive(Copy, Clone, Default)]
struct OptionCost {
    gain: u64,
    extra: u64,
}

type Choices = [OptionCost; 4];

#[derive(Default, Copy, Clone)]
struct Score {
    saved: u64,
    penalty: u64,
    cost: u64,
    reads: u64,
}
impl Score {
    fn units(&self) -> u64 {
        self.saved * 8 - self.penalty
    }
}

fn score(links: &Choices, hits: &[u8; WIDTH], mask: u8) -> Option<Score> {
    if mask & (mask >> 2) != 0 {
        return None;
    }
    let mut s = Score::default();
    for (i, choice) in links.iter().enumerate() {
        if mask & (1 << i) == 0 {
            continue;
        }
        if choice.gain == 0 {
            return None;
        }
        let reads = u64::from(hits[i + 2]);
        let cost = reads * choice.extra;
        s.saved += choice.gain;
        s.cost += cost;
        s.reads += reads;
        s.penalty += choice.gain.min(cost);
    }
    Some(s)
}

fn best(links: &Choices, hits: &[u8; WIDTH]) -> (u8, Score) {
    (0u8..16)
        .filter_map(|mask| score(links, hits, mask).map(|v| (mask, v)))
        .max_by_key(|(mask, v)| (v.units(), v.saved, Reverse(*mask)))
        .expect("empty matching is legal")
}

#[derive(Serialize, Default)]
pub(super) struct Evidence {
    pub decisions: Vec<Value>,
    pub held_out_frames: u64,
    pub held_out_tier_bytes: u64,
    pub held_out_proof_bytes: u64,
    pub held_out_decoded_anchors: u64,
    pub held_out_score_units: u64,
    pub hindsight_units: u64,
    pub regret_units: u64,
}

#[derive(Default)]
struct Totals {
    candidates: u64,
    selected: u64,
    candidate_reads: u64,
    selected_reads: u64,
    greedy: u64,
    optimum: u64,
    saved: u64,
    cost: u64,
    penalty: u64,
}

impl Totals {
    fn validate(&self, arm: &Arm, original: u64, id: StoreId) -> Result<()> {
        let live = arm.demand.as_ref().expect("demand pass");
        let plans = matches!(arm.mode, "planned" | "adaptive");
        let adaptive = arm.mode == "adaptive";
        let capacity = if adaptive { 4096u64 } else { 0 };
        let obs = if adaptive {
            live.pending.count + live.held_out.count + live.hot_tail.count
        } else {
            0
        };
        let m = if plans { self } else { &Totals::default() };
        let on = |n: u64| if plans { n } else { 0 };
        let inv = &arm.inventory;
        let expected = json!({"store_id":id,"head":arm.seal.head,"through":inv.transactions,"mode":arm.mode,
            "capacity":capacity,"observations":obs,"resident":obs.min(capacity),"evicted":obs.saturating_sub(capacity),
            "batches":on(inv.ranges),"transactions":on(inv.transactions),"candidates":m.candidates,
            "selected":m.selected,"candidate_reads":m.candidate_reads,"selected_reads":m.selected_reads,
            "independent_bytes":on(original),"output_bytes":on(inv.frame_bytes),"saved_bytes":m.saved,
            "greedy_saved_bytes":m.greedy,"optimal_saved_bytes":m.optimum,"read_cost_bytes":m.cost,
            "penalty_units":m.penalty,"score_units":m.saved*8-m.penalty});
        ensure(
            live.plan == expected
                && (!plans
                    || (inv.frame_bytes + m.saved == original
                        && m.saved * 8 >= m.optimum * 7
                        && m.optimum >= m.greedy)),
            "packing plan differs from exhaustive matching, window or saving bound",
        )
    }
}

pub(super) fn verify(
    trace: &Trace,
    id: StoreId,
    h: &History,
    arm: &Arm,
    control: &Inventory,
    dense: &Inventory,
) -> Result<Evidence> {
    let inv = &arm.inventory;
    ensure(
        inv.ranges == trace.rounds.len() as u64
            && inv.transactions == inv.ranges * WIDTH as u64
            && inv
                .objects
                .iter()
                .enumerate()
                .all(|(i, o)| o.1 as usize == (i + 1) * WIDTH)
            && inv.transactions == dense.transactions
            && inv.transactions == control.transactions,
        "demand trace did not produce exact six-position ranges",
    )?;
    if matches!(arm.mode, "off" | "independent" | "temporal") {
        h.inspect(id, arm, control)?;
    } else {
        h.check_counters(id, arm, control)?;
    }
    let mut evidence = Evidence::default();
    let mut totals = Totals::default();
    for (r, request) in trace.rounds.iter().enumerate() {
        let first = r * WIDTH;
        let mut choices = Choices::default();
        let mut options = Vec::new();
        let mut greedy = 0u8;
        let empty = [0; WIDTH];
        let hits = if arm.mode == "adaptive" {
            &request.before
        } else {
            &empty
        };
        for (k, choice) in choices.iter_mut().enumerate() {
            let i = first + k + 2;
            let possible = h.expected(id, i, dense, control, "temporal", first)?;
            if possible.0 == 4 {
                let gain = dense.sizes[i]
                    .0
                    .checked_sub(possible.1)
                    .ok_or_else(|| GoalError::Invalid("inverted demand cost".into()))?;
                *choice = OptionCost {
                    gain,
                    extra: (dense.sizes[i - 2].0 + PROOF).saturating_sub(gain),
                };
                if k < 2 || greedy & (1 << (k - 2)) == 0 {
                    greedy |= 1 << k;
                }
                totals.candidates += 1;
                totals.candidate_reads += u64::from(hits[k + 2]);
            }
            options.push(possible);
        }
        let (optimal, max) = best(&choices, &empty);
        let (planned, _) = best(&choices, hits);
        let mask = match arm.mode {
            "adaptive" | "planned" => planned,
            "temporal" => greedy,
            _ => 0,
        };
        let selection = score(&choices, hits, mask).expect("legal choice");
        let (future, want) = best(&choices, &request.after);
        let realized = score(&choices, &request.after, mask).expect("legal choice");
        totals.selected += u64::from(mask.count_ones());
        totals.selected_reads += selection.reads;
        totals.saved += selection.saved;
        totals.cost += selection.cost;
        totals.penalty += selection.penalty;
        totals.greedy += score(&choices, &empty, greedy).expect("legal greedy").saved;
        totals.optimum += max.saved;
        for j in 0..WIDTH {
            let i = first + j;
            let frame = &inv.frames[i];
            if arm.mode != "off" {
                let expected = if j >= 2 && mask & (1 << (j - 2)) != 0 {
                    options[j - 2]
                } else {
                    (
                        dense.frames[i].codec,
                        dense.sizes[i].0,
                        dense.frames[i].digest,
                    )
                };
                ensure(
                    expected == (frame.codec, inv.sizes[i].0, frame.digest)
                        && frame.decoded == dense.frames[i].decoded,
                    "stored frame differs from independent winner or planned link",
                )?;
            }
        }
        evidence.decisions.push(json!({"first":first+1,"gains":choices.map(|e|e.gain),"extra_bytes":choices.map(|e|e.extra),
            "greedy":greedy,"optimal":optimal,"selected":mask,"hindsight":future,
            "saving":selection.saved,"holdout_score":realized.units(),"hindsight_score":want.units()}));
        evidence.hindsight_units += want.units();
        evidence.held_out_score_units += realized.units();
    }
    evidence.regret_units = evidence.hindsight_units - evidence.held_out_score_units;
    totals.validate(arm, dense.frame_bytes, id)?;
    check_traffic(&mut evidence, arm, trace, id)?;
    Ok(evidence)
}

fn check_traffic(e: &mut Evidence, arm: &Arm, trace: &Trace, id: StoreId) -> Result<()> {
    let inv = &arm.inventory;
    let observed = arm.demand.as_ref().expect("demand run");
    let schedule = reads::schedule(&model::objects(inv)?, inv, 0)?;
    let (mut visits, mut before, mut logical) = (0u64, 0u64, 0u64);
    let mut slots = [0u64; 8];
    let mut bill = ledger::Bill::default();
    for (r, round) in trace.rounds.iter().enumerate() {
        for (j, &count) in round.after.iter().enumerate() {
            let count = u64::from(count);
            let i = r * WIDTH + j;
            bill.add(inv, i, PROOF, count);
            visits += count;
            before += u64::from(round.before[j]);
            let anchor = inv.frames[i].anchor.map(|p| p as usize - 1);
            if let Some(base) = anchor {
                e.held_out_decoded_anchors += count * u64::from(inv.frames[base].decoded);
            }
            for index in [Some(i), anchor].into_iter().flatten() {
                e.held_out_frames += count;
                let span = &schedule[index];
                logical += span.length * count;
                for s in span.slots {
                    slots[s] += count * ((span.offset + span.length).div_ceil(2) - span.offset / 2);
                }
            }
        }
    }
    if let Some(sample) = &observed.proofs {
        bill.verify(
            &sample.counters,
            id,
            arm.seal.head,
            inv.transactions,
            sample.shared,
        )?;
    }
    e.held_out_proof_bytes = bill.charged(observed.proofs.as_ref().is_some_and(|p| p.shared));
    e.held_out_tier_bytes = slots.iter().sum();
    let m = &observed.media;
    ensure(
        observed.pending.count == before
            && observed.hot_tail.count == inv.ranges * 4
            && observed.held_out.count == visits
            && observed.frames.frame_reads == e.held_out_frames
            && observed.frames.frame_bytes == logical
            && observed.frames.whole_reads == 0
            && observed.frames.whole_bytes == 0
            && m["slot_read_bytes"] == json!(slots)
            && m["read_bytes"] == e.held_out_tier_bytes
            && m["verified_reads"] == e.held_out_frames
            && m["shard_reads"] == 2 * e.held_out_frames
            && m["pair_checks"] == e.held_out_frames
            && m["pair_rejections"] == 0
            && m["missing"] == 0
            && m["invalid_lengths"] == 0,
        "live held-out span charges differ from inventory",
    )?;
    Ok(())
}
