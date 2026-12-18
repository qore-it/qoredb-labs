use super::*;
use trial::Fault::*;

pub(super) fn verify(a: &trial::Arm, check: &mut Audit<'_>) -> Result<Vec<Value>> {
    let expected = if a.shared {
        trial::FAULTS.as_slice()
    } else {
        &[]
    };
    require(a.incidents.len() == expected.len(), "pair incident count")?;
    let mut receipts = vec![];
    for (event, &f) in a.incidents.iter().zip(expected) {
        let roles = match f {
            Donor => [1, 4],
            Key => [0, 1],
            Spare => [4, 0],
            _ => [0, 0],
        };
        let billed = roles.map(|r| charge(check.layout, r));
        let attempts: &[(u8, &str)] = match f {
            Donor | Key | Spare => &[(3, "Invalid"), (1, "selected"), (2, "Stale")],
            Unready => &[(3, "Unavailable"), (1, "selected"), (2, "selected")],
            Damage => &[(3, "Stale"), (1, "selected"), (2, "Stale")],
            LateDamage | Active => &[(1, "selected"), (2, "Stale")],
            Revoked => &[(3, "Stale")],
            Selector => &[(3, "Corrupt")],
            Drain | Published | Serving => &[(3, "Unavailable")],
            Partial => &[(1, "Unavailable")],
        };
        let mut committed = 0;
        match f {
            Drain | Selector | Revoked => {}
            Published | Serving | Unready => {
                check.current.advance(0, 0);
                check.current.advance(1, 0);
                if f != Unready {
                    check.current.number -= 1;
                }
                committed = 2;
            }
            _ => {
                check.current.advance(0, roles[0]);
                committed = 1;
            }
        }
        let cleaned = match f {
            Donor => 1,
            Unready => 0,
            Damage | LateDamage | Active | Key | Spare => 3,
            _ => 6,
        };
        let old = match f {
            Drain | Selector => check.layout.answer(0),
            Published | Partial => refusal("Unavailable"),
            _ => refusal("Stale"),
        };
        let latest = match f {
            Published | Partial => refusal("Unavailable"),
            Serving | Active => refusal("Stale"),
            _ => check.layout.answer(0),
        };
        require(
            event.fault == f
                && event
                    .attempts
                    .iter()
                    .map(|(n, s)| (*n, s.as_str()))
                    .eq(attempts.iter().copied())
                && event.old == old
                && event.latest == latest
                && event.restored == check.layout.answer(0)
                && event.expired == refusal("Stale")
                && event.charged == billed
                && event.rejected_pin
                && event.blocked == (cleaned > 0)
                && event.cleaned == cleaned
                && event.marker == sha256_hex(&check.layout.page(&check.current)),
            "pair incident: dependency, marker, grants, charge or retirement",
        )?;
        let lost = billed.iter().skip(committed).flatten().sum::<u64>();
        receipts.push(json!({"fault":f,"selected":committed,"cleaned":cleaned,"charged":billed,"unused_preparation_bytes":lost}));
    }
    Ok(receipts)
}
