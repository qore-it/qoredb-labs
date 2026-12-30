use super::{
    WEEK,
    ledger::{self, BodyMode, PPM, Params, RECEIPT_CHECKS, SCALE, SECTOR_BYTES},
};
use serde_json::{Value, json};

// Folio's common denominator times lcm(1..=14). Compare exact rates,
// including the partial week, before rounding for display.
const MULT: u128 = 360_360;
pub const UNIT: u128 = SCALE * MULT;
pub const TRIANGLES: u8 = 31;

pub fn scaled(bytes: u128, den: u128) -> u128 {
    assert_eq!(UNIT % den, 0);
    bytes * (UNIT / den)
}

#[derive(Clone, Copy)]
pub struct Code {
    pub id: u8,
    pub copies: u128,
    pub source: [u128; 5],
    pub probes: [u128; 5],
}

impl Code {
    // ids 1..31 are nonempty direction masks. Larger ids are the
    // uniformly rotated star family; zero denotes a nonexistent plane.
    pub fn new(id: u8) -> Self {
        if id == 0 {
            return Self {
                id,
                copies: 0,
                source: [0; 5],
                probes: [0; 5],
            };
        }
        if id <= TRIANGLES {
            let hit = |c: usize| ledger::mask_has(id, c as u8);
            let extra = scaled(1, 24 * u128::from(id.count_ones()));
            return Self {
                id,
                copies: scaled(7, 3),
                source: std::array::from_fn(|c| scaled(3, 16) + if hit(c) { extra } else { 0 }),
                probes: std::array::from_fn(|c| ledger::retry_sectors(hit(c))),
            };
        }
        let k = u128::from(id - TRIANGLES);
        assert!((2..=14).contains(&k));
        Self {
            id,
            copies: scaled(2 * k + 1, k),
            source: [scaled(3, 16) + scaled(k - 1, 240); 5],
            probes: [k; 5],
        }
    }
    pub fn name(self) -> String {
        match self.id {
            0 => "none".into(),
            i if i <= TRIANGLES => format!("triangle:{i}"),
            i => format!("star:{}", i - TRIANGLES),
        }
    }
    pub fn retained(self, p: &Params, n: u128) -> [u128; 5] {
        self.source.map(|r| {
            let target = self.copies / 16;
            assert_eq!(target * 16, self.copies);
            assert_eq!((r + 2 * target) % p.repair_seconds, 0);
            assert_eq!(self.copies % p.audit_seconds, 0);
            n * ((r + 2 * target) / p.repair_seconds + self.copies / p.audit_seconds)
        })
    }
    pub fn output(self, bytes: u128) -> u128 {
        assert_eq!(2 * self.copies % 604800, 0);
        bytes * (2 * self.copies / 604800)
    }
}

pub fn codes(plane: bool) -> Vec<Code> {
    if !plane {
        return vec![Code::new(0)];
    }
    let mut v = (1..=TRIANGLES).map(Code::new).collect::<Vec<_>>();
    v.extend((2..=14).map(|k| Code::new(TRIANGLES + k)));
    v
}

pub struct Fixed {
    pub n: u128,
    pub cap: u128,
    pub without_receipts: Vec<(u8, [u128; 5])>,
    pub nav: u128,
    pub report: Value,
}

pub fn fixed(p: &Params, pb: u128) -> Fixed {
    let cap = p.shared_cap_bps(pb);
    let old = p.old_frames(pb);
    let n = 1801 * old;
    let y = n * 128;
    let control = Code::new(31);
    let old_traffic = control.retained(p, y);
    let precharged = control.output(WEEK * 128);
    let mut without_receipts = vec![];
    let mut replayed = 0;
    let mut best = u128::MAX;
    for point_mask in 1..=31 {
        let row = std::array::from_fn(|c| {
            let class = c as u8;
            let b = ledger::bill_coeffs(p, pb, point_mask, 31, class, BodyMode::Cyclic, 3);
            assert_eq!(b.numerator_at(PPM) % PPM, 0);
            b.numerator_at(PPM) / PPM * MULT
                - old_traffic[c]
                - precharged
                - ledger::retry_read_bps(true) * UNIT
        });
        // Check the subtraction and reassembly for every old placement,
        // not just the winning cyclic split.
        for r in 1..=31 {
            let layout = Code::new(r);
            let traffic = layout.retained(p, y);
            let mut peak = 0;
            for c in 0..5 {
                let reference =
                    ledger::bill_coeffs(p, pb, point_mask, r, c as u8, BodyMode::Cyclic, 3);
                let sum = row[c]
                    + traffic[c]
                    + layout.output(WEEK * 128)
                    + layout.probes[c] * SECTOR_BYTES * RECEIPT_CHECKS * UNIT;
                assert_eq!(sum * PPM, reference.numerator_at(PPM) * MULT);
                peak = peak.max(sum);
                replayed += 1;
            }
            best = best.min(peak);
        }
        without_receipts.push((point_mask, row));
    }
    let named = ledger::bill_coeffs(p, pb, 15, 16, 0, BodyMode::Cyclic, 3);
    let aligned = ledger::bill_coeffs(p, pb, 15, 16, 0, BodyMode::Aligned, 3);
    assert!(aligned.numerator_at(PPM) > named.numerator_at(PPM));
    assert_eq!(best, named.numerator_at(PPM) / PPM * MULT);
    let first = ledger::first_affordable_ppm(&named, cap, PPM).unwrap();
    assert!(!ledger::bill_fits(&named, first - 1, cap));
    let link = ledger::link_terms(p, pb, 15, 16, 0);
    let named_link = ledger::max_link_numerator(&link, PPM).div_ceil(PPM * ledger::LINK_SCALE);
    let (_, cold, home, _) = ledger::urgent_450gb(p, pb);
    assert!(cold && !home);
    // Stronger than a balanced link for these streams: make one helper
    // send *all* repair input, including the home. This is not a
    // simultaneous foreground-link bound. P alone must fund urgency.
    let x3 = old * (3 * ledger::X0 + ledger::P1 / PPM);
    let source_upper = scaled(p.h, p.repair_seconds)
        + scaled(x3 * 11, 3 * 48 * p.repair_seconds)
        + scaled((144 * n + 512) * (45 + 13), 240 * p.repair_seconds);
    assert!(source_upper <= p.link_cap_bps(pb) * UNIT);
    let p_target = scaled(x3 * 7, 3 * 48 * p.repair_seconds);
    assert!(p_target >= scaled(p.unit_bytes, p.unit_seconds));
    let nav = ledger::POINT_ANSWERS * 512 * UNIT + scaled(old * 901 / 24 * 512, p.audit_seconds);
    let report = json!({"pb":pb,"old_names":n,"cap_bps":cap,"replayed":replayed,
        "folio_peak_bps":best.div_ceil(UNIT),"folio_min_occupancy_ppm":first,
        "folio_named_helper_bps":named_link,"repair_all_sources_upper_bps":source_upper.div_ceil(UNIT),
        "point_target_alone_bps":p_target.div_ceil(UNIT),"link_cap_bps":p.link_cap_bps(pb),
        "direct_clock_and_audit_bps":nav.div_ceil(UNIT),"search_qps":p.search_qps});
    Fixed {
        n,
        cap: cap * UNIT,
        without_receipts,
        nav,
        report,
    }
}

pub fn star_inputs() -> Value {
    Value::Array(
        (2..=14)
            .map(|k| {
                let code = Code::new(TRIANGLES + k);
                let total = 240 * u128::from(k);
                json!({"k":k,"input":total,"source":code.source[0]*total/UNIT,
            "target":code.copies*total/(16*UNIT),"probe":code.probes[0]})
            })
            .collect(),
    )
}
