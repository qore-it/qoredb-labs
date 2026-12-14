//! The row grid a frozen plan must enumerate, built without `study`.

use qoredb_goals::frontier_space::{Architecture, Design, Placement, Plan, Scenario, Terms};
use std::collections::BTreeMap;

/// One Scan control plus Run, Side and Twin with Borrow or Literal at k=1..8.
pub fn designs() -> Vec<Design> {
    let mut out = vec![Design {
        architecture: Architecture::Scan,
        terms: Terms::None,
        indexed: 0,
    }];
    for architecture in [Architecture::Run, Architecture::Side, Architecture::Twin] {
        for terms in [Terms::Borrow, Terms::Literal] {
            for indexed in 1..=8u8 {
                out.push(Design {
                    architecture,
                    terms,
                    indexed,
                });
            }
        }
    }
    out
}

/// Span profile plus both visibility classes of every Mix small setting.
pub fn scenarios(plan: &Plan) -> Vec<Scenario> {
    let mut profiles = vec![(0u128, true)];
    for &small in &plan.mix_small {
        profiles.push((small, false));
        profiles.push((small, true));
    }
    let mut out = Vec::new();
    for (small, private) in profiles {
        for &pb in &plan.sizes_pb {
            for placement in [Placement::Three, Placement::Pair4, Placement::Array8] {
                for helper_pct in [100u128, 25] {
                    out.push(Scenario {
                        small,
                        private,
                        pb,
                        placement,
                        helper_pct,
                    });
                }
            }
        }
    }
    out
}

pub fn key(s: Scenario, d: Design) -> String {
    format!(
        "{}|{}|{}|{:?}|{}|{:?}|{:?}|{}",
        s.small,
        u8::from(s.private),
        s.pb,
        s.placement,
        s.helper_pct,
        d.architecture,
        d.terms,
        d.indexed
    )
}

pub fn expected(plan: &Plan) -> BTreeMap<String, (Scenario, Design)> {
    let designs = designs();
    let mut out = BTreeMap::new();
    for s in scenarios(plan) {
        for &d in &designs {
            out.insert(key(s, d), (s, d));
        }
    }
    out
}
