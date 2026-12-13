//! Intersect publication and cold screens by calendar identity, never by totals.
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    error::Error,
    fs,
    io::{BufRead, Cursor},
};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/prefix-plan.json");
const BODIES: [&str; 5] = ["Raw", "Opaque", "Logs", "Blend", "Shift"];
const PATHS: [&str; 10] = [
    "Solo", "Cut", "Fold", "Stream", "Pipeline", "Public", "Client", "Turn", "Mixed", "Free",
];
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Price {
    body: u64,
    blockers: u8,
    directional: bool,
    overlap: bool,
    uncached: bool,
    worst: bool,
}
#[derive(Deserialize)]
struct Deployment {
    pb: u64,
    layout: String,
    demand: String,
    slow: u64,
    id: usize,
    timing: bool,
    samples: [Price; 5],
}
#[derive(Serialize, Deserialize, Ord, PartialOrd, Eq, PartialEq)]
struct Key {
    pb: u64,
    layout: String,
    demand: String,
    slow: u64,
    shape: String,
}

#[derive(Serialize, Default)]
struct Counts {
    calendars: usize,
    storage: u32,
    joint: [u32; 10],
    directional: [u32; 10],
    overlap: [u32; 10],
    uncached: [u32; 10],
    worst: [u32; 10],
    causal: [u32; 4],
}

#[derive(Clone, Copy, Default)]
struct Fits {
    exact: [bool; 10],
    causal: [bool; 4],
}

fn screens(t: &Value, mix: &Value) -> Result<Vec<Fits>> {
    let rows = t["primary"].as_array().ok_or("missing primary")?;
    if rows.len() != 192 {
        return Err("wrong calendar total".into());
    }
    let mut all = vec![];
    for (i, r) in rows.iter().enumerate() {
        let source = &mix["primary"]["timing"]["rows"][i];
        if r["id"] != i
            || r["case"] != source["case"]
            || r["plan_sha256"] != source["plan_sha256"]
            || r["results"].as_array().is_none_or(|a| a.len() != 10)
        {
            return Err("calendar changed".into());
        }
        let mut fit = Fits::default();
        for (k, &name) in PATHS.iter().enumerate() {
            let path = &r["results"][k];
            if path["mode"] != name {
                return Err("wrong mode".into());
            }
            fit.exact[k] = path["max"].as_u64().is_some_and(|n| n >= 32_000);
            if fit.exact[k] != path["probe"].is_object() {
                return Err("wrong probe".into());
            }
            if matches!(k, 4 | 7) {
                let timers = path["timers"].as_array().ok_or("no timers")?;
                if timers.len() != 2 {
                    return Err("bad timers".into());
                }
                for (j, timer) in timers.iter().enumerate() {
                    if !timer.is_null() && (timer["step"] != 32000 || !fit.exact[k]) {
                        return Err("false timer fit".into());
                    }
                    fit.causal[usize::from(k == 7) * 2 + j] = !timer.is_null();
                }
            }
        }
        all.push(fit);
    }
    Ok(all)
}

impl Counts {
    fn add(&mut self, price: &Price, fit: Fits) {
        self.calendars += 1;
        self.storage += u32::from(price.blockers == 0);
        for (i, ok) in fit.exact.into_iter().enumerate() {
            self.joint[i] += u32::from(ok && price.blockers == 0);
            self.directional[i] += u32::from(ok && price.directional);
            self.overlap[i] += u32::from(ok && price.overlap);
            self.uncached[i] += u32::from(ok && price.uncached);
            self.worst[i] += u32::from(ok && price.worst);
        }
        for (v, ok) in self.causal.iter_mut().zip(fit.causal) {
            *v += u32::from(ok && price.blockers == 0);
        }
    }

    fn matches(&self, prior: &Value) -> bool {
        self.calendars == 192
            && prior["fit"] == self.storage
            && prior["joint"] == self.joint[1]
            && prior["directional"] == self.directional[1]
            && prior["uncached"] == self.uncached[1]
            && prior["overlap"] == self.overlap[1]
            && prior["worst"] == self.worst[1]
    }
}

fn join(ledger: &[u8], topology: &Value, accepted: &[Fits]) -> Result<Vec<Value>> {
    let mut tables = BTreeMap::<Key, Counts>::new();
    for line in Cursor::new(ledger).lines() {
        let row: Deployment = serde_json::from_str(&line?)?;
        let fit = *accepted.get(row.id).ok_or("unknown calendar")?;
        if fit.exact[1] != row.timing {
            return Err("Cut and Topology disagree".into());
        }
        for (i, price) in row.samples.iter().enumerate() {
            let key = Key {
                layout: row.layout.clone(),
                demand: row.demand.clone(),
                slow: row.slow,
                pb: row.pb,
                shape: BODIES[i].into(),
            };
            let dst = tables.entry(key).or_default();
            if dst.calendars != row.id || topology["bodies"][i] != price.body {
                return Err("wrong sample identity".into());
            }
            dst.add(price, fit);
        }
    }
    let mut output = vec![];
    for r in topology["results"]
        .as_array()
        .ok_or("missing prior results")?
    {
        let key: Key = serde_json::from_value(r.clone())?;
        let counts = tables.remove(&key).ok_or("wrong deployment")?;
        if !counts.matches(r) {
            return Err("lost prior screen".into());
        }
        output.push(json!({"deployment":key,"counts":counts}));
    }
    if !tables.is_empty() || output.len() != 480 {
        return Err("wrong deployment count".into());
    }
    Ok(output)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [mix, timing, topology, ledger] = args.as_slice() else {
        return Err("usage: prefix-joint MIX TIMING TOPOLOGY LEDGER".into());
    };
    let spec: Value = serde_json::from_slice(SPEC)?;
    let t = fs::read(timing)?;
    let price = fs::read(ledger)?;
    let cold = fs::read(topology)?;
    let prior = fs::read(mix)?;
    let top: Value = serde_json::from_slice(&cold)?;
    let times: Value = serde_json::from_slice(&t)?;
    if spec["mix_sha256"] != sha256_hex(&prior)
        || spec["topology_sha256"] != sha256_hex(&cold)
        || spec["ledger_sha256"] != sha256_hex(&price)
        || spec["ledger_sha256"] != top["audit"]["ledger_sha256"]
        || times["plan_sha256"] != sha256_hex(SPEC)
        || times["qualification_evidence"] != false
        || spec["modes"] != json!(PATHS)
    {
        return Err("binding mismatch".into());
    }
    let fits = screens(&times, &serde_json::from_slice(&prior)?)?;
    let rows = join(&price, &top, &fits)?;
    println!(
        "{}",
        json!({"schema":"qoredb-prefix/joint/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"timing_sha256":sha256_hex(&t),"ledger_sha256":spec["ledger_sha256"],
        "modes":PATHS,"causal":["Pipeline0","Pipeline32","Turn0","Turn32"],"rows":rows})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_exchange_a_timing_miss_for_a_different_storage_fit() {
        let mut c = Counts::default();
        let mut fit = Fits::default();
        fit.exact[4] = true;
        fit.causal[0] = true;
        let mut b = Price {
            body: 900000,
            blockers: 64,
            directional: true,
            overlap: false,
            uncached: false,
            worst: false,
        };
        c.add(&b, fit);
        b.blockers = 0;
        c.add(&b, Fits::default());
        assert_eq!(c.storage, 1);
        assert_eq!(c.joint[4], 0);
        assert_eq!(c.causal[0], 0);
        assert_eq!(c.directional[4], 1);
    }
}
