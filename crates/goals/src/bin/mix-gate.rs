//! Warm local verification costs, not durable I/O or a service benchmark.
#[path = "mix-gate/model.rs"]
mod model;

use model::*;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{env, error::Error, fs, hint::black_box, time::Instant};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/mix-plan.json");

fn timed<T>(f: impl FnOnce() -> Decision<T>) -> (T, u64) {
    let start = Instant::now();
    let value = black_box(f()).unwrap();
    (value, start.elapsed().as_nanos().try_into().unwrap())
}

fn measure(scope: Scope) -> Value {
    let source = build(scope);
    let copies = [source.clone(), source.clone()];
    let (tags, issue_ns) = timed(|| issue(scope, black_box(&source.bodies)));
    let (left, a_ns) = timed(|| owner(black_box(&copies[0]), scope, &tags, 0));
    let (right, b_ns) = timed(|| owner(black_box(&copies[1]), scope, &tags, 1));
    let publish_ns = |extra| timed(|| publish(black_box(&tags), [&left, &right], extra)).1;
    let extra = Some((&copies[0], scope));
    let content_first = scope.generation % 2 == 1;
    let (content_ns, receipt_ns) = if content_first {
        (publish_ns(extra), publish_ns(None))
    } else {
        let elapsed = publish_ns(None);
        (publish_ns(extra), elapsed)
    };
    let common = issue_ns + a_ns + b_ns;
    json!({"generation":scope.generation,"content_first":content_first,
        "commitments":sha256_hex(tags.as_flattened()),"issue_ns":issue_ns,"owners_ns":[a_ns,b_ns],
        "content_ns":content_ns,"receipt_ns":receipt_ns,
        "content_total_ns":common+content_ns,"receipt_total_ns":common+receipt_ns})
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 1 || fs::read(&args[0])? != PLAN {
        return Err("expected the frozen Mix plan".into());
    }
    let spec: Value = serde_json::from_slice(PLAN)?;
    let mixes: Vec<[u32; 2]> = serde_json::from_value(spec["mixes"].clone())?;
    let n = spec["cpu_frames"].as_u64().unwrap() as usize;
    let mut series = [vec![], vec![], vec![]];
    for repeat in 0..=n {
        for offset in 0..mixes.len() {
            let i = (repeat.saturating_sub(1) + offset) % mixes.len();
            let [small, bulk] = mixes[i];
            series[i].push(measure(Scope {
                small,
                bulk,
                generation: repeat as u32,
            }));
        }
    }
    let cases:Vec<_>=mixes.into_iter().zip(series).map(|([small,bulk],samples)|{
        let data=build(Scope{small,bulk,generation:1});
        let attempted:usize=data.bodies.iter().map(|b|b.bytes.len()).sum();
        let useful:usize=data.bodies.iter().zip(&data.index)
            .filter(|(_,entry)|entry.posting.is_some()).map(|(b,_)|b.bytes.len()).sum();
        assert_eq!(useful,1_000_000);
        json!({"small":small,"bulk":bulk,"samples":samples,"attempted":attempted,"useful":useful,
            "receipt_bytes":2*33*(small+bulk),"rejections":corruptions(&data)})
    }).collect();
    println!(
        "{}",
        json!({"schema":"qoredb-mix/gate/v1","plan_sha256":sha256_hex(PLAN),
        "qualification_evidence":false,"warmup":0,"repeats":n,"mixes":cases})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verified_and_expected_content_agree() {
        let scope = Scope {
            small: 4,
            bulk: 1,
            generation: 11,
        };
        let frame = build(scope);
        let expected = issue(scope, &frame.bodies).unwrap();
        let owners = [0, 1].map(|id| owner(&frame, scope, &expected, id).unwrap());
        for inspect in [None, Some((&frame, scope))] {
            assert_eq!(
                publish(&expected, [&owners[0], &owners[1]], inspect),
                Ok(())
            );
        }
        assert_eq!(corruptions(&frame).len(), 10);
    }
    #[test]
    fn bytes_and_coverage_must_match_before_a_receipt_exists() {
        let scope = Scope {
            small: 4,
            bulk: 1,
            generation: 1,
        };
        let mut candidate = build(scope);
        let tags = issue(scope, &candidate.bodies).unwrap();
        candidate.bodies[4].bytes[8] = 0;
        assert_eq!(owner(&candidate, scope, &tags, 0).err(), Some("coverage"));
        candidate.bodies[4].bytes.clear();
        assert!(owner(&candidate, scope, &tags, 0).is_err());
    }
}
