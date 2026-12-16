use super::*;
pub(crate) fn fixture() -> Observation {
    let model::Lengths {
        compact,
        dense,
        delta,
    } = model::lengths([7; 16]).unwrap();
    let first = dense[1] - delta[0];
    let last = dense[2] - delta[1];
    let dense_stored = sum(&dense).unwrap();
    let plan = Plan {
        store_id: [7; 16],
        head: HEAD,
        through: THROUGH,
        mode: Mode::Planned,
        capacity: 0,
        observations: 0,
        resident: 0,
        evicted: 0,
        batches: RANGES,
        transactions: THROUGH,
        candidates: CANDIDATES,
        selected: 1,
        candidate_reads: 0,
        selected_reads: 0,
        independent_bytes: dense_stored,
        output_bytes: dense_stored - first,
        saved_bytes: first,
        greedy_saved_bytes: first,
        optimal_saved_bytes: first,
        read_cost_bytes: 0,
        penalty_units: 0,
        score_units: first * 8,
    };
    let adaptive = Plan {
        mode: Mode::Adaptive,
        capacity: CAPACITY,
        observations: HITS,
        resident: HITS,
        candidate_reads: HITS,
        output_bytes: dense_stored - last,
        saved_bytes: last,
        score_units: last * 8,
        ..plan
    };
    let cold = Plan {
        mode: Mode::Adaptive,
        capacity: CAPACITY,
        observations: 0,
        resident: 0,
        candidate_reads: 0,
        ..plan
    };
    let recovered = Plan {
        mode: Mode::Planned,
        batches: 0,
        transactions: 0,
        candidates: 0,
        selected: 0,
        independent_bytes: 0,
        output_bytes: 0,
        saved_bytes: 0,
        greedy_saved_bytes: 0,
        optimal_saved_bytes: 0,
        score_units: 0,
        ..plan
    };
    let disabled = Plan {
        mode: Mode::Off,
        ..recovered
    };
    Observation {
        rows: ROWS,
        hot_rows: HOT_ROWS,
        head: HEAD,
        through: THROUGH,
        ranges: RANGES,
        compact_stored: sum(&compact).unwrap(),
        compact_lengths: compact,
        dense_stored,
        dense_lengths: dense,
        temporal_stored: plan.output_bytes,
        temporal_lengths: [dense[0], delta[0], dense[2]],
        planned: plan,
        planned_lengths: [dense[0], delta[0], dense[2]],
        adaptive,
        adaptive_lengths: [dense[0], dense[1], delta[1]],
        cold,
        cold_lengths: [dense[0], delta[0], dense[2]],
        late: Plan {
            observations: HITS + ANSWERS + 2,
            resident: HITS + ANSWERS + 2,
            ..adaptive
        },
        first_gain: first,
        last_gain: last,
        planned_middle_spans: 2,
        adaptive_middle_spans: 1,
        adaptive_last_spans: 2,
        answers: ANSWERS,
        recovered,
        recovered_layout: true,
        disabled,
        audits: AUDITS,
        refusals: REFUSALS,
    }
}
