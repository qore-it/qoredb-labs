use std::collections::BTreeSet;

use serde::Serialize;

use super::{Design, Intent, Journal, MAIN, Owner, Pointer, Scope, Source, WINDOWS, event};

const PATTERNS: [(&str, [u8; 4]); 3] = [
    ("edge", [0, 6, 1, 7]),
    ("overlap", [2, 4, 3, 5]),
    ("outside", [8, 9, 8, 9]),
];
const PERIOD: usize = 24;

#[derive(Clone, Copy, Debug, Serialize)]
struct Config {
    profile: &'static str,
    mix: &'static str,
    r: usize,
    h: usize,
    anchored: bool,
    b: usize,
}

#[derive(Default, Debug, Eq, PartialEq, Serialize)]
struct Window {
    changes: [usize; 4],
    installs: usize,
    delta_units: usize,
    probes: usize,
    base_units: usize,
    fork_units: usize,
    maintenance: usize,
    service: Vec<usize>,
}

impl Window {
    fn record_write(
        &mut self,
        design: Design,
        c: Config,
        group: usize,
        touched: usize,
        keys: usize,
    ) {
        self.changes[group] = touched;
        let (data, local) = match design {
            Design::Index(_) | Design::Summary if touched > 0 => (keys, 1 + touched),
            Design::Colocate if c.anchored && touched > 0 => (8, 0),
            _ => (0, 0),
        };
        let coordination = if data != 0 {
            self.installs += 1;
            c.b
        } else {
            0
        };
        self.delta_units += data;
        let charge = coordination + data + local;
        self.maintenance += charge;
        self.service.push(20 + charge);
    }
}

fn run_window(design: Design, keys: [u8; 4], c: Config) -> Window {
    let mut sources = [Source::new(MAIN), Source::new(Scope { branch: 1, ..MAIN })];
    let mut owners = sources.each_ref().map(|s| Owner::build(design, s));
    let units = if design == Design::Colocate { 4 } else { 1 };
    let mut window = Window {
        base_units: owners[0].replicas() * units,
        ..Window::default()
    };
    let mut divergent = BTreeSet::new();
    let mut journal = Journal::default();
    for (group, key) in keys.into_iter().enumerate() {
        let branch = group % 2;
        let (next, packet) = sources[branch].stage(&[event(key, 1, true), event(key, 2, false)]);
        let owner = &mut owners[branch];
        let changed = owner.install(&packet).unwrap();
        window.record_write(design, c, group, changed.len(), packet.updates.len());
        if branch == 1 {
            divergent.extend(changed);
        }
        sources[branch] = next;
        let source = &sources[branch];
        for offset in 0..c.r {
            let i = group * c.r + offset;
            let selected = if c.mix == "wide" { 3 } else { i % 4 };
            let ptr = Pointer {
                window: selected,
                revision: i as u64,
            };
            let fence = owner.fence(source);
            let proof = owner.read(fence, ptr).unwrap();
            assert_eq!(proof.answer, source.replay(WINDOWS[selected]));
            let request = Intent {
                id: i,
                scope: source.scope,
                amount: 7,
            };
            assert_eq!(
                journal.publish(owner, fence, ptr, &proof, request, false),
                Ok(i + 1)
            );
            window.probes += proof.probes;
            let hops = if design == Design::Forward { 3 } else { 2 };
            window.service.push(12 + 4 * hops + proof.probes - 1);
        }
    }
    assert_eq!(journal.0.len(), 4 * c.r);
    assert!(journal.0.iter().all(|(_, effects)| *effects == [-7, 7]));
    assert!(sources.iter().all(|s| s.events.len() == 4));
    window.fork_units = divergent.len() * units;
    window
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
struct Score {
    foreground: usize,
    transfers: usize,
    total: usize,
    peak: usize,
    wait: usize,
    debt: usize,
    pass: bool,
}

fn score(window: &Window, c: Config) -> Score {
    let offers = 4 * (c.r + 1) * c.h;
    let mut end = 0;
    let mut peak = 0;
    let mut wait = 0;
    let mut foreground = 0;
    for (i, &ticks) in window.service.iter().cycle().take(offers).enumerate() {
        let arrival = i * PERIOD;
        let start = arrival.max(end);
        end = start + ticks;
        wait = wait.max(start - arrival);
        peak = peak.max(end - arrival);
        foreground += ticks;
    }
    let transfers = 2 * (window.base_units + window.fork_units);
    let total = foreground + transfers;
    Score {
        foreground,
        transfers,
        total,
        peak,
        wait,
        debt: end.saturating_sub(offers * PERIOD),
        pass: total * 10 <= 9 * PERIOD * offers && peak <= 32,
    }
}

fn cell(c: Config, keys: [u8; 4]) {
    let evaluate = |design| {
        let window = run_window(design, keys, c);
        let result = score(&window, c);
        (window, result)
    };
    let remote = evaluate(Design::Forward);
    let colocated = evaluate(Design::Colocate);
    let direct = evaluate(Design::Summary);
    let indexes: Vec<_> = (0..64)
        .map(|layout| evaluate(Design::Index(layout)))
        .collect();
    assert_eq!(direct, indexes[0]);
    let raw = indexes.iter().map(|(_, s)| s.total).min().unwrap();
    let best = indexes
        .iter()
        .enumerate()
        .filter(|(_, (_, s))| s.pass)
        .min_by_key(|(id, (_, s))| (s.total, s.peak, *id))
        .map(|(id, _)| id);
    let costs: Vec<_> = indexes
        .iter()
        .map(|(_, s)| [s.total, s.peak, s.wait, s.debt])
        .collect();
    for (window, result) in indexes.iter().chain([&colocated, &direct]) {
        let reads = 4 * c.r;
        let local = window.maintenance + window.probes - reads;
        assert_eq!(
            result.total,
            remote.1.total - 4 * reads * c.h + local * c.h + result.transfers
        );
    }
    println!(
        "locality-cell {}",
        serde_json::json!({
            "config":c, "forward":remote, "colocate":colocated,
            "summary":direct, "elementary":indexes[63], "minimum":raw,
            "best":best, "selected":best.map(|i| &indexes[i]), "layouts":costs,
        })
    );
}

#[test]
fn predicate_locality() {
    for (profile, keys) in PATTERNS {
        for mix in ["rotate", "wide"] {
            for r in [1, 2, 4, 8] {
                for h in [1, 16] {
                    for anchored in [false, true] {
                        for b in [0, 4] {
                            cell(
                                Config {
                                    profile,
                                    mix,
                                    r,
                                    h,
                                    anchored,
                                    b,
                                },
                                keys,
                            );
                        }
                    }
                }
            }
        }
    }
}
