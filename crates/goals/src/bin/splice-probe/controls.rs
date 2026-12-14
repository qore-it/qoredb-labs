use super::*;
use splice::{Item, verify};

pub(super) fn run() -> Result<Vec<&'static str>> {
    let base = body(5);
    let index = Index::build(&base, 1024)?;
    let edits = splice::fixture("Shift", 1)?;
    let other = Index::build(&body(6), 1024)?;
    let grant = context(1024, 5, Some(index.seal()));
    let h = grant.current;
    let intact = grant.propose(Some(&index), h, &edits)?;
    let mut checks = Vec::new();
    let mut deny = |name, accepted| -> Result<()> {
        if accepted {
            return Err(format!("unexpected exposure: {name}").into());
        }
        checks.push(name);
        Ok(())
    };
    for (name, header) in [
        ("tenant", Header { tenant: 2, ..h }),
        ("branch", Header { branch: 1, ..h }),
        ("actor", Header { actor: 0, ..h }),
        ("policy", Header { policy: 8, ..h }),
        ("object", Header { object: 0, ..h }),
        ("retry", Header { retry: 0, ..h }),
        ("order", Header { order: 4, ..h }),
        (
            "predecessor",
            Header {
                predecessor: [0; 32],
                ..h
            },
        ),
        ("generation", Header { generation: 3, ..h }),
    ] {
        deny(name, grant.propose(Some(&index), header, &edits).is_ok())?;
    }
    for (name, access) in [
        ("missing", Access::Missing),
        ("withdrawn", Access::Withdrawn),
        ("foreign", Access::Foreign),
    ] {
        deny(
            name,
            Grant { access, ..grant }
                .propose(Some(&index), h, &edits)
                .is_ok(),
        )?;
    }
    let proof = index.prove(&edits)?;
    let test = |proof: &[Item]| verify(N, Some(index.seal()), 1024, &edits, proof).is_ok();
    deny("substitution", test(&other.prove(&edits)?))?;
    deny("omission", test(&proof[1..]))?;
    let mut wrong = proof.clone();
    wrong.reverse();
    deny("permutation", test(&wrong))?;
    let mut wrong = proof.clone();
    let Some(Item::Closed(s)) = wrong.iter_mut().find(|v| matches!(v, Item::Closed(_))) else {
        return Err("no retained interval".into());
    };
    s.count ^= 1;
    deny("posting", test(&wrong))?;
    let mut shifted = edits.clone();
    shifted[0].at = 2;
    let different = grant.propose(Some(&index), h, &shifted)?;
    deny(
        "changed_range",
        compare(&intact, &[intact.clone(), different]).is_ok(),
    )?;
    deny(
        "one_owner",
        compare(&intact, std::slice::from_ref(&intact)).is_ok(),
    )?;
    Ok(checks)
}

#[test]
fn challenge_set_and_geometry() {
    assert_eq!(run().unwrap().len(), 18);
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..GENERATIONS * CASES {
        assert!(seen.insert(case(i)));
    }
    assert_eq!(seen.len(), 640);
}
