//! Independent physical inventory and raw audit/rebuild floor, not a service price.
use super::*;

#[derive(Serialize)]
pub(super) struct Object {
    pub name: String,
    pub end: u64,
    pub bytes: u64,
    pub slots: [usize; 3],
    #[serde(skip)]
    pub code_slots: Option<[usize; 4]>,
}

fn route(digest: [u8; 2]) -> [usize; 3] {
    let first = digest[0] & 3;
    [0, 1, 2].map(|i| {
        let pair = (first + i) & 3;
        usize::from((pair << 1) | ((digest[1] >> pair) & 1))
    })
}

fn unpaired(digest: [u8; 2]) -> [usize; 3] {
    let mut index = u16::from_be_bytes(digest) % 56;
    for a in 0..6 {
        for b in a + 1..7 {
            for c in b + 1..8 {
                if index == 0 {
                    return [a, b, c];
                }
                index -= 1;
            }
        }
    }
    unreachable!("56 triples")
}

pub(super) fn outages() -> Vec<u8> {
    (0..3)
        .flat_map(|a| (a + 1..4).map(move |b| (3 << (2 * a)) | (3 << (2 * b))))
        .collect()
}

pub(super) fn objects(inv: &Inventory) -> Result<Vec<Object>> {
    inv.objects
        .iter()
        .enumerate()
        .map(|(i, (name, end))| {
            let digest = name
                .as_bytes()
                .get(..4)
                .and_then(|s| std::str::from_utf8(s).ok())
                .and_then(|s| u16::from_str_radix(s, 16).ok())
                .ok_or_else(|| qoredb_goals::GoalError::Invalid("bad pool digest".into()))?;
            Ok(Object {
                name: name.clone(),
                end: *end,
                bytes: inv.sizes[*end as usize - 1].1,
                slots: route(digest.to_be_bytes()),
                code_slots: inv.code_slots.get(i).copied(),
            })
        })
        .collect()
}

fn floor(logical: u64, stored: u64, share: u64, pb: u64) -> Value {
    let payload = pb as u128 * 1_000_000_000_000_000;
    let loss = (payload * share as u128).div_ceil(logical as u128);
    let bodies = (payload * stored as u128).div_ceil(logical as u128);
    let audit = (3 * bodies).div_ceil(30 * 86400);
    let replacement = loss.div_ceil(7 * 86400);
    let total = audit + 3 * replacement;
    let available = pb as u128 * 4_000_000_000;
    json!({"pb":pb,"audit_bps":audit,"donor_bps":replacement,"write_bps":replacement,
        "readback_bps":replacement,"required_bps":total,"usable_bps":available,
        "fits_raw_pool_only":total<=available})
}

fn placement(items: &[Object], logical: u64, triple: impl Fn(&Object) -> [usize; 3]) -> Value {
    let mut bytes = [0u64; 8];
    let mut lost = [0u64; 6];
    let masks = outages();
    let mut total = 0;
    for obj in items {
        total += obj.bytes;
        let slots = triple(obj);
        for i in slots {
            bytes[i] += obj.bytes;
        }
        for (i, &mask) in masks.iter().enumerate() {
            if slots.iter().all(|&s| mask & (1 << s) != 0) {
                lost[i] += obj.bytes;
            }
        }
    }
    let largest = *bytes.iter().max().unwrap();
    let paired = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| p[0] + p[1])
        .max()
        .unwrap();
    let prices = |basis, max| [2, 10, 50].map(|pb| floor(basis, total, max, pb));
    json!({"member_bytes":bytes,"largest_member_bytes":largest,"largest_pair_bytes":paired,
        "retained_bytes":total*3,"paired_loss_unavailable_bytes":lost,
        "one_member":prices(total,largest),"one_pair":prices(total,paired),
        "encoded_member":prices(logical,largest),"encoded_pair":prices(logical,paired)})
}

pub(super) fn price(items: &[Object], logical: u64) -> Value {
    let mut donors = [[0u64; 8]; 8];
    for o in items {
        for lost in o.slots {
            let donor = o
                .slots
                .into_iter()
                .find(|s| *s != lost)
                .expect("distinct slots");
            donors[lost][donor] += o.bytes;
        }
    }
    let largest = *donors.iter().flatten().max().expect("donor matrix");
    let rates = [2, 10, 50].map(|pb| {
        let required = (pb as u128 * 1_000_000_000_000_000 * largest as u128)
            .div_ceil(logical as u128 * 7 * 86400);
        let full = pb * 800_000_000u64;
        json!({"pb":pb,"required_bps":required,"full_bps":full,"quarter_bps":full/4,
            "fits_full":required<=full as u128,"fits_quarter":required<=(full/4) as u128})
    });
    json!({"assumptions":"raw and observed object expansion; 30 day audit, 7 day replacement including read-back; no foreground traffic or audit credit",
        "external_payload_bytes":logical,"pool_donor_bytes":donors,"busiest_encoded_link":rates,
        "paired_loss_masks":outages(),
        "fixed_full":placement(items,logical,|_|[0,2,4]),
        "unpaired":placement(items,logical,|o|unpaired(u16::from_str_radix(&o.name[..4],16).expect("verified digest").to_be_bytes())),
        "pool":placement(items,logical,|o|o.slots)})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_placement_inputs_survive_every_pair_of_pair_losses() {
        let masks = outages();
        assert_eq!(masks.len(), 6);
        let mut totals = [0; 8];
        let mut failures = [0; 6];
        for n in 0..=u16::MAX {
            let slots = route(n.to_be_bytes());
            for i in slots {
                totals[i] += 1;
            }
            let plain = unpaired(n.to_be_bytes());
            for (j, m) in masks.iter().enumerate() {
                assert!(slots.iter().any(|s| m & (1 << s) == 0));
                failures[j] += usize::from(plain.iter().all(|s| m & (1 << s) != 0));
            }
        }
        assert_eq!(totals, [24576; 8]);
        assert!(failures.iter().all(|n| *n > 0));
    }

    #[test]
    fn raw_floor_charges_readback_and_separates_uneven_placements() {
        assert_eq!(floor(8, 8, 3, 2)["fits_raw_pool_only"], true);
        assert_eq!(floor(8, 8, 6, 2)["fits_raw_pool_only"], false);
        assert_eq!(floor(10000, 10000, 5731, 2)["fits_raw_pool_only"], false);
        assert_eq!(floor(10000, 10000, 5730, 2)["fits_raw_pool_only"], true);
        assert_eq!(floor(4, 8, 3, 2)["fits_raw_pool_only"], false);
        assert_eq!(
            floor(8, 8, 3, 50)["write_bps"],
            floor(8, 8, 3, 50)["readback_bps"]
        );
    }
}
