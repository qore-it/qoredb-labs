use super::*;
use data::{Field, Table};
use sha2::{Digest, Sha256};

// Reconstruct offsets from the lengths of independently serialized writes.
fn rebuild(record: &[u8]) -> Result<Vec<Field>> {
    let (page, body) = record
        .split_at_checked(4096)
        .ok_or_else(|| bad("short field record"))?;
    let n = u32::from_le_bytes(page[..4].try_into().expect("page")) as usize;
    let index: Value =
        serde_json::from_slice(page.get(4..4 + n).ok_or_else(|| bad("bad page size"))?)?;
    let entries = index["requests"]
        .as_array()
        .ok_or_else(|| bad("missing entries"))?;
    require(
        entries.len() == 8 && body.len() <= 20480,
        "unsupported record tier",
    )?;
    let mut selected = vec![];
    for (group, entry) in entries.iter().enumerate() {
        let [id, base, len, _, verdict]: [Value; 5] = serde_json::from_value(entry.clone())?;
        let (id, base, len): (u64, u16, u16) = serde_json::from_value(json!([id, base, len]))?;
        let end = usize::from(base) + usize::from(len);
        let raw = body
            .get(usize::from(base)..end)
            .ok_or_else(|| bad("invalid entry"))?;
        let input: Value = serde_json::from_slice(raw)?;
        require(input["id"] == id, "wrong transaction id")?;
        if verdict != "Committed" {
            continue;
        }
        let writes = input["writes"]
            .as_array()
            .ok_or_else(|| bad("missing writes"))?;
        let array = serde_json::to_vec(writes)?;
        require(
            raw.strip_suffix(b"}").is_some_and(|x| x.ends_with(&array))
                && (1..=4).contains(&writes.len()),
            "writes not at expected canonical boundary",
        )?;
        let mut pos = end - array.len();
        for (ordinal, write) in writes.iter().enumerate() {
            let key: u8 = serde_json::from_value(write["key"].clone())?;
            let time: i64 = serde_json::from_value(write["time"].clone())?;
            let edit = serde_json::to_vec(&write["edit"])?;
            let offset = pos + b"{\"edit\":".len();
            require(
                body.get(offset..offset + edit.len()) == Some(&edit),
                "edit outside expected span",
            )?;
            let start = offset as u16;
            let len = edit.len() as u16;
            let mut stamp = b"Q73E".to_vec();
            stamp.extend(id.to_be_bytes());
            stamp.extend([group as u8, ordinal as u8, key]);
            stamp.extend(time.to_be_bytes());
            stamp.extend(start.to_be_bytes());
            stamp.extend(len.to_be_bytes());
            stamp.extend(edit);
            selected.push(Field {
                group: group as u8,
                ordinal: ordinal as u8,
                key,
                time,
                start,
                len,
                digest: Sha256::digest(stamp).into(),
            });
            pos += serde_json::to_vec(write)?.len() + 1;
        }
        require(pos + 1 == end, "unaccounted input bytes")?;
    }
    Ok(selected)
}

pub(in crate::order_check) fn charged(
    record: &[u8],
    key: Option<u8>,
) -> Result<(u64, Option<u64>)> {
    let table = rebuild(record)?;
    let all = table.iter().map(|f| u64::from(f.len)).sum();
    let point = key
        .map(|k| {
            table
                .iter()
                .find(|f| f.key == k)
                .map(|f| u64::from(f.len))
                .ok_or_else(|| bad("uncovered dependency"))
        })
        .transpose()?;
    Ok((all, point))
}

pub(super) fn expected(domain: [u8; 16], shape: Shape) -> Result<Table> {
    let image = file::oracle::image(domain, shape)?;
    image
        .records
        .iter()
        .map(|r| rebuild(r))
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| bad("expected three field tables"))
}

#[test]
fn independently_address_every_committed_edit() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let tables = expected([47; 16], shape).unwrap();
        for (g, fields) in tables.iter().enumerate() {
            let count = if shape == Shape::Guarded && g != 0 {
                20
            } else {
                32
            };
            assert_eq!(fields.len(), count);
            assert!(fields.iter().all(|f| f.len == 482));
            assert!(
                fields
                    .windows(2)
                    .all(|p| p[0].start + p[0].len < p[1].start)
            );
        }
    }
}
