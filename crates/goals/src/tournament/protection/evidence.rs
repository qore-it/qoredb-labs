use super::{capacity::Stock, *};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Duty {
    Predecessor,
    Guarded,
    Reply,
    Terminal,
    Occupancy,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Observation {
    pub setup: [u8; 32],
    pub duty: Duty,
    pub bytes: u64,
    pub ns: u64,
}

fn sizes(stock: &Stock) -> [u64; 5] {
    let tag = if stock.path == Path::Append { 0 } else { TAG };
    let detached = stock.path == Path::Detached;
    let copies = if detached { 3 } else { 1 };
    [
        HANDOFF + tag,
        (24_576 + tag) * copies,
        (28_672 + tag) * copies,
        if detached { 2 * CLOSE } else { CLOSE },
        stock.device().volume,
    ]
}

const ROLES: [Duty; 5] = [
    Duty::Predecessor,
    Duty::Guarded,
    Duty::Reply,
    Duty::Terminal,
    Duty::Occupancy,
];

fn validate(stock: &Stock, measurements: &[Observation]) -> Result<[u64; 5]> {
    ensure(
        measurements.len() == 5 && measurements[0].setup != [0; 32],
        "missing matched service observations",
    )?;
    let bytes = sizes(stock);
    let mut times = [0; 5];
    for m in measurements {
        let i = ROLES
            .iter()
            .position(|&r| r == m.duty)
            .ok_or_else(|| GoalError::Invalid("unknown role".into()))?;
        ensure(
            m.setup == measurements[0].setup && m.bytes == bytes[i] && times[i] == 0 && m.ns > 0,
            "unmatched setup, size or duplicate duty",
        )?;
        times[i] = m.ns;
    }
    Ok(times)
}

/// Check a matched set of bounds against time only. The setup identifier does not attest provenance.
pub fn screen_panel(
    layout: &Value,
    priced: &[u8],
    path: Path,
    seal: usize,
    link_gbps: u64,
    observations: &[Observation],
) -> Result<Value> {
    let stock = Stock::new(path)?;
    let times = validate(&stock, observations)?;
    ensure(seal < 2, "unsupported protection family")?;
    let base = choice::prices(layout, priced)?;
    let rows = clocks::inputs(&base[0])?;
    clocks::panel(&rows[seal], &stock, seal, link_gbps, times)
}

pub(super) fn requirements(rows: &[Vec<clocks::Row>; 2]) -> Result<Value> {
    let mut records = vec![];
    for path in Path::ALL {
        let stock = Stock::new(path)?;
        let sizes = sizes(&stock);
        let duties = ROLES
            .iter()
            .zip(sizes)
            .map(|(role, size)| json!({"role":role,"bytes":size}))
            .collect::<Vec<_>>();
        records.push(json!({"path":path,"duties":duties,"shared_setup_required":true}));
    }
    let stock = Stock::new(Path::Append)?;
    let shapes = sizes(&stock);
    let probe = |id: u8, times: [u64; 5]| {
        std::array::from_fn::<_, 5, _>(|i| Observation {
            setup: [id; 32],
            duty: ROLES[i],
            bytes: shapes[i],
            ns: times[i],
        })
    };
    let a = probe(1, [1_000, 32_000, 32_000, 1_000, 600_000_000]);
    let b = probe(2, [16_000, 16_000, 16_000, 16_000, 600_000_000]);
    let fake = [a[0], b[1], b[2], a[3], a[4]];
    let bill = |t| clocks::panel(&rows[0], &stock, 0, 100, t);
    let first = bill(validate(&stock, &a)?)?;
    let second = bill(validate(&stock, &b)?)?;
    let optimistic = bill(fake.map(|m| m.ns))?;
    let mut narrow = a;
    narrow[1].bytes = 4096;
    let mut duplicate = a;
    duplicate[4] = a[1];
    ensure(
        first["timing_only"] == false
            && second["timing_only"] == false
            && optimistic["timing_only"] == true
            && validate(&stock, &fake).is_err()
            && validate(&stock, &narrow).is_err()
            && validate(&stock, &duplicate).is_err()
            && validate(&stock, &a[..4]).is_err(),
        "undetected duty substitution",
    )?;
    Ok(
        json!({"requirements":records,"synthetic_counterexample":{"a":a,"b":b,"a_result":first,
        "b_result":second,"spliced":fake,"unsafe_price":optimistic,"spliced_rejected":true},
        "observations":[
            {"source":"D048","paired_ns":646641,"reason":"local persistence only"},
            {"source":"7450","bytes":4096,"typical_ns":15000,"p99_ns":65000,"reason":"different size and load"},
            {"source":"5060","bytes":4096,"average_ns":10000,"reason":"mean and unmatched persistence boundary"},
            {"source":"RMS-300","gb":[8,16],"write_bps":5000000000u64,"reason":"no matched hold-up or completion bound"}
        ],
        "missing":["matched serial service and loaded tails","verified surviving placements and durable fencing",
            "power-cut survival and repeat discharge","simultaneous drain, replacement, audit and growth",
            "approved cost limits, energy and inventory","representative history"],
        "complete_panels":0,"hardware_verified":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_and_identity_are_joint_constraints() {
        for path in Path::ALL {
            let stock = Stock::new(path).unwrap();
            let bytes = sizes(&stock);
            let records = std::array::from_fn::<_, 5, _>(|i| Observation {
                setup: [27; 32],
                duty: ROLES[i],
                bytes: bytes[i],
                ns: 5 + i as u64,
            });
            let mut reversed = records;
            reversed.reverse();
            assert_eq!(validate(&stock, &reversed).unwrap(), [5, 6, 7, 8, 9]);
            for i in 0..5 {
                let mut bad = records;
                bad[i].bytes -= 1;
                assert!(validate(&stock, &bad).is_err());
                let mut bad = records;
                bad[i].setup = [29; 32];
                assert!(validate(&stock, &bad).is_err());
                let mut bad = records;
                bad[i].ns = 0;
                assert!(validate(&stock, &bad).is_err());
            }
        }
    }
}
