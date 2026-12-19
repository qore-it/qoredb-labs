use super::*;
use trial::{Fault, Fault::*};

fn trace(f: Fault) -> (&'static [&'static str], &'static [usize], usize) {
    match f {
        Held => (
            &[
                "published",
                "Claimed",
                "Unavailable",
                "Unavailable",
                "published",
                "Unavailable",
                "removed:6",
                "admitted",
                "Unavailable",
                "release",
                "removed:4",
            ],
            &[1, 2, 1, 0],
            0,
        ),
        AfterOne => (
            &[
                "published",
                "Unlinked",
                "Unavailable",
                "Unavailable",
                "published",
                "Unavailable",
                "removed:6",
                "admitted",
                "Unavailable",
                "release",
                "removed:4",
            ],
            &[1, 2, 1, 0],
            0,
        ),
        Replay => (
            &[
                "published",
                "removed:4",
                "published",
                "Stale",
                "removed:4",
                "published",
                "Stale",
                "removed:4",
            ],
            &[1, 0, 1, 0, 1, 0],
            0,
        ),
        Revoke => (&["published", "Stale", "Unavailable"], &[1], 4),
        Swap | Alias => (&["published", "Corrupt", "Unavailable"], &[1], 4),
        Partial => (&["published", "Unavailable", "Unavailable"], &[1], 3),
        PartialAfter => (
            &["published", "published", "Unavailable", "Unavailable"],
            &[1, 2],
            9,
        ),
        Draining | Published | Serving => (&["published", "Unavailable"], &[1, 1], 10),
        Marker => (&["published", "Corrupt"], &[1, 1], 10),
    }
}

pub(super) fn verify(arm: &trial::Arm, x: &Layout, state: &mut State) -> Result<Vec<Value>> {
    let expected = if arm.queued {
        trial::FAULTS.as_slice()
    } else {
        &[]
    };
    require(
        arm.incidents.len() == expected.len(),
        "retire incident count",
    )?;
    let mut out = vec![];
    for (a, &f) in arm.incidents.iter().zip(expected) {
        let (steps, depths, recovered) = trace(f);
        let schedule: &[usize] = match f {
            Held | AfterOne | PartialAfter | Draining | Published | Serving | Marker => &[0, 1],
            Replay => &[0, 0, 0],
            _ => &[0],
        };
        let mut charges = vec![];
        let mut markers = vec![];
        for &j in schedule {
            charges.extend(ROLES[j].map(|r| pair::charge(x, r)));
            if j == 0 || !matches!(f, Draining | Marker) {
                apply(state, ROLES[j]);
            }
            markers.push(sha256_hex(&x.page(state)));
        }
        let valid_replay = if f == Replay {
            a.reused.len() == 4
                && a.reused[0].iter().all(|&x| x != 0)
                && a.reused.iter().all(|v| *v == a.reused[0])
        } else {
            a.reused.is_empty()
        };
        let old = refusal(if f == Published {
            "Unavailable"
        } else {
            "Stale"
        });
        let live = match f {
            Published => refusal("Unavailable"),
            Serving => refusal("Stale"),
            _ => x.answer(0),
        };
        require(
            a.fault == f
                && a.trace
                    .iter()
                    .map(|v| v.0.as_str())
                    .eq(steps.iter().copied())
                && a.trace.iter().all(|m| CLOCK.contains(&m.1))
                && a.trace.windows(2).all(|p| p[0].1 < p[1].1)
                && a.depths == depths
                && a.charged == charges
                && a.markers == markers
                && valid_replay
                && a.old == old
                && a.live == live
                && a.wrong_pin
                && a.expired == refusal("Stale")
                && a.stale_ticket == "Stale"
                && a.blocked == (recovered != 0)
                && a.recovered == recovered
                && a.restored == x.answer(0),
            "retire incident: claim order, incarnation, selection, charge or recovery",
        )?;
        out.push(json!({"fault":f,"depths":depths,"charged":charges,"recovered":recovered,"markers":markers}));
    }
    Ok(out)
}
