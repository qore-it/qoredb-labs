//! One balanced 24-bit band. Split out a loss-consistent tariff per tier.
use super::{
    WEEK,
    bill::{Market, Workload},
    cost::rate,
    ledger::Params,
    loom::{Geometry, RAM},
    planes::{Code, Fixed, TRIANGLES, UNIT, scaled},
    traffic::{self, SECONDS, Tier},
};
use serde_json::{Value, json};

const PAGE: u128 = 512;
const PIN: u128 = 64;
const SEAL: u128 = 32;
const RULE: u128 = 8;
const HITS: u128 = 1801;
const SETUP: [u8; 3] = [30, 1, TRIANGLES + 10];

#[derive(Clone, Copy)]
enum Mode {
    Pooled,
    Cached,
    Recheck,
    Proof,
    Retries,
    Refill,
    Fold,
}
impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Pooled => "pooled",
            Self::Cached => "held_sources",
            Self::Recheck => "reread_sources",
            Self::Proof => "external_proof",
            Self::Retries => "proof_and_hits",
            Self::Refill => "scattered_refill",
            Self::Fold => "end_fold",
        }
    }
}

#[derive(Clone, Copy)]
struct Band {
    g: Geometry,
    packs: u128,
    pilot: u128,
    route: u128,
    seals: u128,
    growing_seals: u128,
}

impl Band {
    fn new(g: Geometry) -> Self {
        assert_eq!((g.h, g.b, g.ordinal), (24, 24, 8));
        assert!(g.a.is_multiple_of(g.b));
        let packs = WEEK / g.b;
        // Conditional alternative: a two-bit/member base pilot,
        // rounded within each arena. Not an implemented constructor.
        let pilot = g.arenas * PIN
            + (g.arenas - g.extra) * g.n.div_ceil(4)
            + g.extra * (g.n + 1).div_ceil(4);
        let route = pilot + RULE * WEEK;
        let seals = SEAL * (g.pages(0) + (g.names() * 96).div_ceil(PAGE));
        let growing_seals = SEAL * (packs + (WEEK * 96).div_ceil(PAGE));
        Self {
            g,
            packs,
            pilot,
            route,
            seals,
            growing_seals,
        }
    }

    fn packet(self) -> u128 {
        self.g.b * RULE + PIN
    }

    fn info(self) -> Value {
        let g = self.g;
        let rounds = 7 * g.a / g.b;
        assert_eq!(self.packs, g.arenas * rounds);
        let held = g.b * PAGE * g.arenas;
        let future_pilot = PIN + (g.n + 1 + 7 * g.a).div_ceil(4);
        let old = ((g.n + 1).div_ceil(g.b) + rounds) * (PAGE + SEAL);
        let new = (g.n + 1 + 7 * g.a).div_ceil(g.b) * (PAGE + SEAL);
        let route = PIN + (g.n + 1).div_ceil(4) + rounds * self.packet();
        let upper = route + old + future_pilot + new;
        let literal = g.cuts() + PIN * g.arenas + RULE * WEEK;
        let pilot_room = RAM
            .checked_sub(held + PIN * g.arenas + RULE * WEEK)
            .unwrap();
        let total = 8_000_000 * pilot_room;
        let last = total / g.names();
        assert!(last * g.names() <= total && (last + 1) * g.names() > total);
        // Replay packets in publication order, keeping only the latest
        // binding in RAM. Keeping *every* prior binding costs more.
        let all_bindings = self.route + held + self.packs * PIN;
        assert!(all_bindings > RAM);
        json!({"h":g.h,"ordinal":g.ordinal,"occupancy":g.b,"arenas":g.arenas,
            "packs":self.packs,"packs_per_arena":rounds,"old_pilot_with_pins":self.pilot,
            "resident":self.route,"source_buffer":held,"with_buffer":self.route+held,
            "resident_fit":self.route+held<=RAM,"literal":literal,"literal_fit":literal<=RAM,
            "max_pilot_microbits_per_name":last,"one_arena_refill":route,
            "with_old_bindings":all_bindings,
            "refill_all":self.pilot+self.packs*self.packet(),
            "one_arena_fold_overlap_logical":upper,"proof_stock":self.seals,
            "new_proof":self.growing_seals,"authority_packet":self.packet(),
            "max_rules_per_arena":7*g.a})
    }

    fn duty(self, mode: Mode) -> Workload {
        let g = self.g;
        let mut w = Workload {
            written: self.packs * PAGE,
            ..Workload::stocked(g)
        };
        if matches!(mode, Mode::Pooled) {
            return w;
        }
        w.stock += self.pilot + self.seals;
        w.written += self.packet() * self.packs + self.growing_seals;
        if !matches!(mode, Mode::Refill) {
            // A full, direct stream of the pilot and all journal records.
            w.plain = self.pilot + self.packs * self.packet();
        }
        match mode {
            Mode::Recheck | Mode::Proof => w.reads += WEEK,
            Mode::Retries => {
                w.hits = HITS;
                // Fresh and retry membership proofs, plus four outcome seals.
                w.reads += WEEK + 6 * HITS * SECONDS;
            }
            Mode::Fold => {
                let data = PAGE + SEAL;
                w.plain += data * (g.pages(0) + self.packs);
                w.written += data * g.pages(7)
                    + g.arenas * PIN
                    + (g.arenas - g.extra) * (g.n + 7 * g.a).div_ceil(4)
                    + g.extra * (g.n + 1 + 7 * g.a).div_ceil(4);
            }
            _ => {}
        }
        w
    }
}

// One more external verification sector on some fraction of admissions.
// The limiting loss may differ from the loss at zero added requests.
fn extra_limit(p: &Params, f: &Fixed, band: Band) -> Value {
    let w = band.duty(Mode::Cached);
    let k = Code::new(SETUP[1]);
    let peak = |calls: u128| {
        (0..5)
            .map(|c| w.class(p, f, c, SETUP) + PAGE * calls * UNIT * k.probes[c])
            .max()
            .unwrap()
    };
    let last = (0..5)
        .map(|c| f.cap.checked_sub(w.class(p, f, c, SETUP)).unwrap() / (k.probes[c] * PAGE * UNIT))
        .min()
        .unwrap();
    assert!(peak(last) <= f.cap && peak(last + 1) > f.cap);
    assert_eq!(
        peak(WEEK / SECONDS),
        (0..5)
            .map(|c| band.duty(Mode::Proof).class(p, f, c, SETUP))
            .max()
            .unwrap()
    );
    json!({"extra_per_second":last,"lower_bps":rate(peak(last)),"next_bps":rate(peak(last+1)),
        "max_ppm":(last*1_000_000/(WEEK/SECONDS)).min(1_000_000)})
}

#[derive(Clone, Copy)]
struct Load {
    nvme: Tier,
    block: Tier,
    object: Tier,
    loss: usize,
    selector: bool,
}
impl Load {
    fn total(self) -> u128 {
        self.nvme.rate() + self.block.rate() + self.object.rate()
    }
}

fn price(p: &Params, f: &Fixed, b: Band, mode: Mode, size: u128) -> Vec<Load> {
    let w = b.duty(mode);
    let index = Code::new(SETUP[1]);
    let tape = Code::new(SETUP[2]);
    let mut rows = vec![];
    for loss in 0..5 {
        for selector in [false, true] {
            let (nvme, mut block, mut object) =
                traffic::common(p, f, loss, selector, size, 8 << 20);
            block.custody(p, index, loss, w.stock * 3, w.written * 3);
            block.gets(w.reads * index.probes[loss], size);
            if matches!(mode, Mode::Refill) {
                // One direct, independently rounded pilot and each of
                // its update packets. Count a possible short final request.
                let g = b.g;
                let first = (PIN + g.n.div_ceil(4)).div_ceil(size) * size;
                let last = (PIN + (g.n + 1).div_ceil(4)).div_ceil(size) * size;
                assert!(first <= 262_144 && last <= 262_144 && b.packet() <= size);
                block.gets(g.arenas - g.extra, first);
                block.gets(g.extra, last);
                block.gets(b.packs, size);
            } else {
                block.read(scaled(w.plain, SECONDS));
            }
            object.gets(4 * w.hits * SECONDS * tape.probes[loss], PAGE);
            let row = Load {
                nvme,
                block,
                object,
                loss,
                selector,
            };
            if size == PAGE && !matches!(mode, Mode::Refill) {
                assert_eq!(row.total(), w.class(p, f, loss, SETUP));
            }
            rows.push(row);
        }
    }
    rows
}

fn report_load(rows: &[Load], cap: u128, mode: Mode, size: u128) -> Value {
    let v = rows.iter().copied().max_by_key(|r| r.total()).unwrap();
    let profile = [true, false].map(|aws| {
        let (name, block, object, lanes, remote) = if aws {
            (
                "AWS",
                "EBS",
                "S3",
                v.block.lanes(3000, 125),
                v.block.rate() + v.object.rate(),
            )
        } else {
            (
                "Local",
                "SSD",
                "RustFS",
                v.block.lanes(20_000, 500),
                v.object.rate(),
            )
        };
        json!({"name":name,"scratch":"NVMe","mutable":block,"online":object,
            "remote_bps":rate(remote),"hypothetical_lanes":lanes})
    });
    let peaks = |role: fn(&Load) -> Tier| {
        let bytes = rows.iter().map(|r| role(r).rate()).max().unwrap();
        let calls = rows.iter().map(|r| role(r).calls()).max().unwrap();
        json!({"bps":rate(bytes),"weekly_requests":calls})
    };
    json!({"mode":mode.label(),"block_size":size,"class":v.loss,"selector":v.selector,
        "bps":rate(v.total()),"fits_transfer":v.total()<=cap,"profiles":profile,
        "independent_block":peaks(|r|r.block),"independent_object":peaks(|r|r.object),
        "nvme":v.nvme.report(),"block":v.block.report(),"object":v.object.report()})
}

pub fn panel(p: &Params, f: &Fixed, g: Geometry) -> Value {
    let b = Band::new(g);
    let mut costs = vec![];
    let mut modes = vec![];
    for mode in [
        Mode::Pooled,
        Mode::Cached,
        Mode::Recheck,
        Mode::Proof,
        Mode::Retries,
        Mode::Refill,
        Mode::Fold,
    ] {
        let w = b.duty(mode);
        let mut data = json!({"mode":mode.label(),"stock":w.stock,"outgoing":w.written,
            "index_requests":w.reads,"direct_bytes":w.plain,"extra_pairs_s":w.hits});
        if !matches!(mode, Mode::Refill) {
            let book = Market::new(p, f, w);
            data["best_512"] = book.report(w.written, w.plain);
        }
        for size in [512, 4096] {
            let rows = price(p, f, b, mode, size);
            let load = report_load(&rows, f.cap, mode, size);
            if size == 512 && !matches!(mode, Mode::Refill) {
                assert!(data["best_512"]["bps"].as_u64().unwrap() <= load["bps"].as_u64().unwrap());
            }
            costs.push(load);
        }
        modes.push(data);
    }
    json!({"placement":SETUP,"geometry":b.info(),"rates":costs,"charges":modes,
        "extra_bound":extra_limit(p,f,b),
        "provider_measured":false,"monetary_quote":false})
}
