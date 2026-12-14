use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    select_space::{Plan, search},
    temporal::{KEYS, SHAPES, original},
};
use serde_json::json;
use std::error::Error;

const SPEC: &[u8] = include_bytes!("../../../../docs/research/select-plan.json");
const PLAN: &[u8] = include_bytes!("../../../../docs/research/select-protocol.md");

fn main() -> Result<(), Box<dyn Error>> {
    let mut rows = vec![];
    for shape in SHAPES {
        let all = original(shape);
        for key in 0..KEYS {
            let band = |b: u8| {
                all.iter()
                    .filter(|v| v.band == b && v.key == all[key].key)
                    .map(|v| v.effective)
                    .collect()
            };
            for branch in 0..3 {
                let plan = Plan {
                    schema: "qoredb-goals/select-space/v1".into(),
                    task: TaskKey::new("qoredb.multi-pb", "temporal-ordinal-selection"),
                    early: band(0),
                    late: band(branch + 1),
                    budget: 18,
                };
                let report = search(&serde_json::to_vec(&plan)?)?;
                rows.push(
                    json!({"shape":shape,"key":key,"branch":branch,"plan":plan,"report":report}),
                );
            }
        }
    }
    println!(
        "{}",
        json!({"schema":"qoredb-select/switches/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"protocol_sha256":sha256_hex(PLAN),"rows":rows})
    );
    Ok(())
}
