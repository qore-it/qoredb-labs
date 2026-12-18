//! Replay the quorum chain and the application seal chain independently.
use super::*;
use order::wave::{Shape, WIDTH};

pub(in crate::order_check) mod series;
#[cfg(test)]
mod tests;

#[derive(Serialize)]
struct Change {
    key: u8,
    time: i64,
    value: String,
}

#[derive(Serialize)]
struct Intent {
    id: u64,
    guard: Option<()>,
    changes: Vec<Change>,
}

#[derive(Serialize)]
struct Group {
    first: u64,
    number: u64,
    items: Vec<Intent>,
}

#[derive(Serialize)]
struct Marker {
    branch: u8,
    prior: u64,
    request_hash: String,
    kind: &'static str,
}

pub(in crate::order_check) struct Expected {
    pub runs: Vec<Run>,
    pub pins: Vec<Value>,
    pub views_sha256: String,
    pub cuts: Vec<String>,
    pub calls: Vec<Vec<(Value, Value)>>,
    pub trains: Vec<String>,
    pub singles: Vec<String>,
    pub offers: Vec<String>,
    pub pages: Vec<Value>,
    pub delivered: Vec<String>,
}

fn apply(pin: &mut Pin, latest: &mut u64, t: &Input<'_>, verdict: &str) -> Result<()> {
    let update = verdict == "Committed";
    let mut changes = vec![];
    if update {
        for w in &t.writes {
            let value = serde_json::to_string(&(Option::<Version>::None, &w.edit))?;
            changes.push(Change {
                key: w.key,
                time: w.time,
                value,
            });
        }
        // All generated updates include a left-lane key.
        require(
            changes.iter().any(|w| w.key < 128),
            "missing left-lane write",
        )?;
    }
    let marker = Marker {
        branch: 0,
        prior: *latest,
        request_hash: digest_of(&(t.actor, t, verdict))?,
        kind: if update { "Update" } else { "Control" },
    };
    changes.push(Change {
        key: 255,
        time: 0,
        value: serde_json::to_string(&marker)?,
    });
    let next = pin.through + 1;
    let group = Group {
        first: next,
        number: next,
        items: vec![Intent {
            id: t.id,
            guard: None,
            changes,
        }],
    };
    pin.commitment = digest_of(&(
        pin.domain,
        "Batch",
        pin.epoch,
        &pin.commitment,
        *latest,
        group,
    ))?;
    pin.through = next;
    pin.group = next;
    pin.checkpoint += 1;
    if update {
        *latest = next;
    }
    Ok(())
}

fn window<'a>(
    g: usize,
    shape: Shape,
    base: &'a View,
    oracle: &Oracle,
    calls: &mut Vec<(Value, Value)>,
) -> Result<Vec<Input<'a>>> {
    let mut inputs = vec![];
    for j in 0..WIDTH {
        let i = (g * WIDTH + j) as u8;
        let mut t = Input {
            actor: 0,
            id: 100 + u64::from(i),
            base,
            reads: vec![],
            spans: vec![],
            writes: vec![],
            unique: vec![],
        };
        let latest = |key| Read {
            key,
            select: json!("Latest"),
            seen: None,
        };
        let mut choice = None;
        if shape == Shape::Reply && g > 0 {
            calls.push((
                json!({"Read":[oracle.head,0,{"View":[0,null]}]}),
                json!({"Answer":{"View":base}}),
            ));
            if j == 0 {
                let key = 2 * (i - 8);
                let doc = oracle
                    .feed
                    .iter()
                    .flat_map(|d| &d.changes)
                    .find(|d| d.key == key)
                    .ok_or_else(|| bad("no predecessor document"))?;
                t.reads.push(Read {
                    seen: Some((doc.id, doc.time)),
                    ..latest(key)
                });
                choice = Some(doc.edit.clone());
                calls.push((json!({"Observe":[oracle.head,0,base,key,"Latest"]}),
                    json!({"Answer":{"Point":{"view":base,"key":key,"select":"Latest","document":doc}}})));
            }
        }
        if shape == Shape::Guarded && g > 0 {
            match j {
                0 => {
                    t.spans.push((0, 2));
                    t.reads.extend([latest(0), latest(1)]);
                }
                1 => {
                    t.unique.push(2);
                    t.writes.push(Put {
                        key: 2,
                        time: 10,
                        edit: json!({"Put":order::payload(i,2,472)}),
                    });
                }
                2 => t.reads.push(Read {
                    key: 0,
                    select: json!({"Effective":1}),
                    seen: None,
                }),
                _ => {}
            }
        }
        if !(shape == Shape::Guarded && g > 0 && matches!(j, 1 | 2)) {
            for key in [2 * i, 2 * i + 1, 128 + 2 * i, 129 + 2 * i] {
                t.writes.push(Put {
                    key,
                    time: 10,
                    edit: choice
                        .take()
                        .unwrap_or_else(|| json!({"Put":order::payload(i,key,472)})),
                });
            }
        }
        inputs.push(t);
    }
    Ok(inputs)
}

pub(in crate::order_check) fn expected(domain: [u8; 16], shape: Shape) -> Result<Expected> {
    let (base, mut oracle) = genesis(domain);
    let origin = oracle.head.clone();
    let cfg = config(domain);
    let mut pin = base.cut.clone();
    let mut pins = vec![json!(pin)];
    let mut views = vec![base];
    let mut latest = 0;
    let mut runs = vec![];
    let mut singles = vec![];
    let mut offers = vec![];
    let mut calls = vec![];
    let mut pages = vec![];
    let mut delivered = vec![];
    for g in 0..3 {
        let view = View {
            branch: 0,
            policy: 0,
            cut: if shape == Shape::Reply {
                pin.clone()
            } else {
                views[0].cut.clone()
            },
        };
        let mut reads = vec![];
        let inputs = window(g, shape, &view, &oracle, &mut reads)?;
        calls.push(reads);
        let parent = oracle.head.clone();
        let first = oracle.feed.len();
        let run = oracle.run(&inputs, true)?;
        for (request, (_, verdict)) in inputs.iter().zip(&run.claims) {
            apply(&mut pin, &mut latest, request, verdict)?;
            pins.push(json!(pin));
            if g == 0 || shape != Shape::Abandon {
                views.push(View {
                    branch: 0,
                    cut: pin.clone(),
                    policy: 0,
                });
            }
        }
        let page = &oracle.feed[first..];
        pages.push(json!(page));
        delivered.push(digest_of(&page)?);
        offers.push(digest_of(&(
            "quorum/offer/v1",
            &cfg,
            2,
            "InlineSeal",
            &run.keys,
        ))?);
        singles.push(digest_of(&(
            "quorum/waves/v1",
            &cfg,
            2,
            &parent,
            [&run.keys],
        ))?);
        runs.push(run);
    }
    let trains = if shape == Shape::Reply {
        vec![]
    } else {
        let keys = runs.iter().map(|r| &r.keys).collect::<Vec<_>>();
        vec![digest_of(&("quorum/waves/v1", &cfg, 2, origin, keys))?]
    };
    Ok(Expected {
        runs,
        pins,
        views_sha256: digest_of(&views)?,
        cuts: oracle.cuts,
        calls,
        trains,
        singles,
        offers,
        pages,
        delivered,
    })
}
