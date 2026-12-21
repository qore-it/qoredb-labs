use qoredb_goals::convergence::{
    causal::portfolio::{Book, Cost, Quote},
    layout,
};
use serde_json::{Value, json};
use std::{
    fs,
    process::Command,
    sync::{Mutex, OnceLock},
};

struct Inputs {
    layout: Value,
    priced: Vec<u8>,
    upstream: Vec<u8>,
}

#[path = "portfolio/choice_clock.rs"]
mod choice_clock;
#[path = "portfolio/inventory.rs"]
mod inventory;
#[path = "portfolio/obligations.rs"]
mod obligations;
#[path = "portfolio/protection.rs"]
mod protection;
#[test]
fn dependency_graph_admission() {
    let raw = inputs();
    let result =
        qoredb_goals::tournament::obligations::admission(&raw.layout, &raw.priced).unwrap();
    println!("{result}");
    assert_eq!(result["admitted"], true);
    assert_eq!(result["first_winning_overlap_ns"], 2678);
    assert_eq!(result["blocking"][0]["margin_ns"], 494);
    assert_eq!(result["blocking"][1]["margin_ns"], -2183);
    assert_eq!(result["overlap"][1]["margin_ns"], 1017);
}
#[path = "portfolio/replay.rs"]
mod replay;

fn inputs() -> &'static Inputs {
    static CACHE: OnceLock<Inputs> = OnceLock::new();
    CACHE.get_or_init(|| {
        let root = tempfile::tempdir().unwrap();
        let prices = root.path().join("prices.json");
        let routes = root.path().join("routes.json");
        for (command, plan, flag, source, out) in [
            (
                "finite-prices",
                "../../docs/research/finite-plan.json",
                "--inputs",
                std::path::Path::new("../../docs/research/finite-inputs.json"),
                &prices,
            ),
            (
                "upstream-study",
                "../../docs/research/upstream-plan.json",
                "--prices",
                prices.as_path(),
                &routes,
            ),
        ] {
            let run = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
                .args([command, "--plan", plan, flag])
                .arg(source)
                .arg("--out")
                .arg(out)
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
        }
        let priced = fs::read(prices).unwrap();
        let upstream = fs::read(routes).unwrap();
        let owner = include_bytes!("fixtures/owner-066.receipt.json");
        let layout = layout::space(&priced, &upstream, owner).unwrap();
        Inputs {
            layout,
            priced,
            upstream,
        }
    })
}

fn shared() -> &'static Mutex<Book> {
    static BOOK: OnceLock<Mutex<Book>> = OnceLock::new();
    BOOK.get_or_init(|| {
        let inputs = inputs();
        Mutex::new(Book::new(&inputs.layout, &inputs.priced).unwrap())
    })
}

fn default() -> Cost {
    Cost::default()
}

fn check_arithmetic(quote: &Quote) {
    let witness = &quote.witness;
    assert_eq!(witness["margin_ns"].as_i64(), Some(quote.best_margin_ns));
    let budget = witness["budget_ns"].as_u64().unwrap();
    let cpu_budget = witness["cpu_budget_ns"].as_u64().unwrap();
    let time = witness["time_ns"].as_i64().unwrap();
    let cpu = witness["cpu_ns"].as_i64().unwrap();
    let count = witness["count"].as_u64().unwrap();
    assert_eq!(cpu_budget, budget * 4);
    let time_margin = (i128::from(budget) - i128::from(time)).div_euclid(i128::from(count));
    let cpu_margin = (i128::from(cpu_budget) - i128::from(cpu)).div_euclid(i128::from(count));
    assert_eq!(
        i64::try_from(time_margin.min(cpu_margin)).unwrap(),
        quote.best_margin_ns
    );
}

#[test]
fn baseline_matches_d073_view_and_fields_with_one_fit_each() {
    let book = shared();
    let mut book = book.lock().unwrap_or_else(|error| error.into_inner());
    let view = book.quote(default()).unwrap();
    assert_eq!(view.fits, 1);
    assert_eq!(view.best_margin_ns, 68);
    check_arithmetic(&view);
    let w = &view.witness;
    assert_eq!(w["label"], "steady:0:1000");
    assert_eq!(w["loss"], "late");
    assert_eq!(w["g"], 100);
    assert_eq!(w["pending"], false);
    assert_eq!(w["tuple"], json!([500, 500, 32, 500]));
    assert_eq!(w["budget_ns"], 800_000_000);
    assert_eq!(w["cpu_budget_ns"].as_u64(), Some(3_200_000_000));
    assert_eq!(w["time_ns"], 799_136_951);
    assert_eq!(w["cpu_ns"], 729_747_736);
    assert_eq!(w["work"], 204_800);
    assert_eq!(w["online"], 153_024);

    let fields = book
        .quote(Cost {
            fields: true,
            ..default()
        })
        .unwrap();
    assert_eq!(fields.fits, 1);
    assert_eq!(fields.best_margin_ns, 2);
    check_arithmetic(&fields);
    let w = &fields.witness;
    assert_eq!(w["label"], "steady:0:1000");
    assert_eq!(w["tuple"], json!([500, 500, 32, 500]));
    assert_eq!(w["time_ns"], 799_966_109);
    assert_eq!(w["cpu_ns"], 730_576_894);
    assert_eq!(w["online"], 155_136);
}

#[test]
fn baseline_cold_is_compact_and_pins_seven_calendars_and_allocations() {
    let book = shared();
    let mut book = book.lock().unwrap_or_else(|error| error.into_inner());
    let quote = book.quote(default()).unwrap();
    assert_eq!(quote.cold["calendars"].as_array().map(Vec::len), Some(7));
    assert_eq!(quote.cold["order"], 1_083_273_391);
    assert!(!quote.cold.to_string().contains("observations"));
    assert!(quote.cold.to_string().len() < 4096);
    let links = quote.cold["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    for (link, g, fits, first, kind, pct) in [
        (&links[0], 50, false, None, "max_cap_failure", 300),
        (&links[1], 100, true, Some(297), "preceding_failure", 296),
    ] {
        assert_eq!(link["g"], g);
        assert_eq!(link["fits"], fits);
        let allocations = link["allocations"].as_array().unwrap();
        assert_eq!(allocations.len(), 3);
        for (allocation, (owners, lanes)) in allocations.iter().zip([(2u64, 11u64), (3, 8), (6, 4)])
        {
            assert_eq!(allocation["owners"], owners);
            assert_eq!(allocation["lanes"], lanes);
            assert_eq!(allocation["first_pct"].as_u64(), first);
            assert_eq!(allocation["failure"]["kind"], kind);
            assert_eq!(allocation["failure"]["pct"], pct);
            assert!(
                !allocation["failure"]["failed_scenarios"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
    }
}

#[test]
fn validation_rejects_bounds_and_hot_cap_limits() {
    let book = shared();
    let mut book = book.lock().unwrap_or_else(|error| error.into_inner());
    for bad in [
        Cost {
            extra_wire: 65_537,
            ..default()
        },
        Cost {
            extra_pass: 1_048_577,
            ..default()
        },
        Cost {
            extra_bodies: 17,
            ..default()
        },
        Cost {
            rounds: 9,
            ..default()
        },
        Cost {
            stages: 9,
            ..default()
        },
        Cost {
            hot_bytes: 65_537,
            ..default()
        },
    ] {
        assert!(book.quote(bad).is_err(), "{bad:?}");
    }
    for edge in [
        Cost {
            extra_wire: 65_536,
            ..default()
        },
        Cost {
            extra_pass: 1_048_576,
            ..default()
        },
        Cost {
            extra_bodies: 16,
            ..default()
        },
        Cost {
            rounds: 8,
            ..default()
        },
        Cost {
            stages: 8,
            ..default()
        },
        Cost {
            hot_bytes: 65_536,
            ..default()
        },
    ] {
        assert!(book.quote(edge).is_ok(), "{edge:?}");
    }
    let base = book.quote(default()).unwrap();
    let spare = book
        .quote(Cost {
            hot_bytes: 4_096,
            ..default()
        })
        .unwrap();
    assert_eq!(spare.fits, base.fits);
    assert_eq!(spare.best_margin_ns, base.best_margin_ns);
    assert_eq!(spare.witness, base.witness);
    for hot in [4_097u64, 65_536] {
        let quote = book
            .quote(Cost {
                hot_bytes: hot,
                ..default()
            })
            .unwrap();
        assert_eq!(quote.fits, 0);
        assert_eq!(quote.best_margin_ns, i64::MIN);
        assert!(quote.witness.is_null());
    }
}

#[test]
fn folding_is_exactly_reversible_by_one_separate_round() {
    let book = shared();
    let mut book = book.lock().unwrap_or_else(|error| error.into_inner());
    let base = book.quote(default()).unwrap();
    let folded = book
        .quote(Cost {
            fold: true,
            ..default()
        })
        .unwrap();
    let restored = book
        .quote(Cost {
            fold: true,
            rounds: 1,
            ..default()
        })
        .unwrap();
    assert_eq!(restored.fits, base.fits);
    assert_eq!(restored.best_margin_ns, base.best_margin_ns);
    assert_eq!(restored.witness, base.witness);
    assert!(folded.best_margin_ns > base.best_margin_ns);
    assert!(folded.fits >= base.fits);
    let wb = &base.witness;
    let wf = &folded.witness;
    assert_eq!(wb["label"], wf["label"]);
    assert_eq!(wb["tuple"], wf["tuple"]);
    assert_eq!(wb["work"], wf["work"]);
    assert_eq!(wb["online"], wf["online"]);
    let count = wb["count"].as_i64().unwrap();
    let tuple = wb["tuple"].as_array().unwrap();
    let write = tuple[1].as_i64().unwrap();
    let flight = tuple[3].as_i64().unwrap();
    assert_eq!(
        wb["time_ns"].as_i64().unwrap() - wf["time_ns"].as_i64().unwrap(),
        count * (2 * flight + write)
    );
    assert_eq!(
        wb["cpu_ns"].as_i64().unwrap() - wf["cpu_ns"].as_i64().unwrap(),
        count * 4 * write
    );
    let separate = book
        .quote(Cost {
            rounds: 1,
            ..default()
        })
        .unwrap();
    assert_eq!(separate.fits, 0);
    assert!(separate.best_margin_ns < base.best_margin_ns);
}

#[test]
fn next_pass_byte_failure_matches_d073_margins() {
    let book = shared();
    let mut book = book.lock().unwrap_or_else(|error| error.into_inner());
    for (fields, pass, fits) in [
        (false, 2_176, 1),
        (false, 2_177, 0),
        (true, 64, 1),
        (true, 65, 0),
    ] {
        let quote = book
            .quote(Cost {
                fields,
                extra_pass: pass,
                ..default()
            })
            .unwrap();
        assert_eq!(quote.fits, fits, "fields={fields} pass={pass}");
        if fits == 1 {
            assert_eq!(quote.best_margin_ns, 0);
            check_arithmetic(&quote);
        } else {
            assert!(quote.best_margin_ns < 0);
        }
    }
    let bodies = book
        .quote(Cost {
            extra_bodies: 1,
            ..default()
        })
        .unwrap();
    assert_eq!(bodies.fits, 0);
    assert!(bodies.best_margin_ns < 0);
}

#[test]
fn stages_charge_durable_time_and_double_cpu() {
    let book = shared();
    let mut book = book.lock().unwrap_or_else(|error| error.into_inner());
    let base = book.quote(default()).unwrap();
    let staged = book
        .quote(Cost {
            stages: 1,
            ..default()
        })
        .unwrap();
    assert_eq!(staged.fits, 0);
    assert!(staged.best_margin_ns < base.best_margin_ns);
    let wb = &base.witness;
    let ws = &staged.witness;
    assert_eq!(wb["label"], ws["label"]);
    assert_eq!(wb["tuple"], ws["tuple"]);
    assert_eq!(wb["work"], ws["work"]);
    assert_eq!(wb["online"], ws["online"]);
    let count = wb["count"].as_i64().unwrap();
    let local = wb["local_ns"].as_i64().unwrap();
    assert_eq!(
        ws["time_ns"].as_i64().unwrap() - wb["time_ns"].as_i64().unwrap(),
        count * local
    );
    assert_eq!(
        ws["cpu_ns"].as_i64().unwrap() - wb["cpu_ns"].as_i64().unwrap(),
        count * 2 * local
    );
}

#[test]
fn extra_wire_is_charged_in_timing_and_cold_order_with_cache() {
    let book = shared();
    let mut book = book.lock().unwrap_or_else(|error| error.into_inner());
    let base = book.quote(default()).unwrap();
    let one = book
        .quote(Cost {
            extra_wire: 1,
            ..default()
        })
        .unwrap();
    assert_eq!(one.fits, 1);
    assert_eq!(one.best_margin_ns, base.best_margin_ns - 1);
    assert_eq!(one.cold["order"].as_u64(), Some(1_083_273_391 + 12_563));
    assert_eq!(one.cold["links"], base.cold["links"]);
    let fields = book
        .quote(Cost {
            fields: true,
            extra_wire: 1,
            ..default()
        })
        .unwrap();
    assert_eq!(fields.cold, one.cold);
    let max = book
        .quote(Cost {
            extra_wire: 65_536,
            ..default()
        })
        .unwrap();
    assert_eq!(
        max.cold["order"].as_u64(),
        Some(1_083_273_391 + 65_536 * 12_563)
    );
    let links = max.cold["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    let link100 = &links[1];
    assert_eq!(link100["allocations"][0]["first_pct"], 297);
    assert_eq!(link100["allocations"][0]["failure"]["pct"], 296);
    assert_eq!(max.fits, 0);
    assert_eq!(max.best_margin_ns, base.best_margin_ns - 5_243);
}

#[test]
fn new_rejects_altered_pins() {
    let inputs = inputs();
    assert!(Book::new(&inputs.layout, &inputs.priced).is_ok());
    assert!(Book::new(&json!({"schema": "changed"}), &inputs.priced).is_err());
    let mut changed_layout = inputs.layout.clone();
    changed_layout["tamper"] = json!(true);
    assert!(Book::new(&changed_layout, &inputs.priced).is_err());
    let mut changed_priced = inputs.priced.clone();
    changed_priced.push(b' ');
    assert!(Book::new(&inputs.layout, &changed_priced).is_err());
}
