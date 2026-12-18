use super::*;

pub(super) fn bytes(
    parts: &[encoding::Expected],
    s: &Series,
    patches: bool,
) -> Result<(Vec<u8>, Vec<bool>)> {
    let mut out = vec![];
    let mut flags = vec![];
    let mut pack = 0u32;
    let mut routes = 0u32;
    let mut docs = s.documents.iter();
    for (part, rows) in parts.iter().zip(s.rows.chunks(wire::SLOTS)) {
        let widths = rows
            .iter()
            .map(|(input, d)| {
                let n = input["writes"]
                    .as_array()
                    .ok_or_else(|| bad("route width"))?
                    .len() as u8;
                Ok(n + if d["verdict"] == "Committed" { 8 } else { 0 })
            })
            .collect::<Result<Vec<u8>>>()?;
        require(
            widths.chunks(24).all(|w| w == &widths[..24]),
            "changed guarded visibility",
        )?;
        let mut block = vec![0; 2];
        block.extend(pack.to_le_bytes());
        block.extend(routes.to_le_bytes());
        block.extend([1, 0]);
        block.extend(&part.root[..105]);
        for pair in widths[..24].as_chunks::<2>().0 {
            block.push(pair[0] + 16 * pair[1]);
        }
        let ordered = docs
            .by_ref()
            .take(64 * 72)
            .map(|doc| Ok((number(doc, "key")? as u8, number(doc, "time")? as u8)))
            .collect::<Result<Vec<_>>>()?;
        require(ordered.len() == 64 * 72, "missing segment documents")?;
        let mut extra = ordered[..72].iter().map(|p| p.0).collect::<Vec<_>>();
        extra.extend(ordered.iter().step_by(72).map(|p| p.1));
        for (i, &(key, time)) in ordered.iter().enumerate() {
            if key != ordered[i % 72].0 || time != ordered[i / 72 * 72].1 {
                extra.extend((i as u16).to_le_bytes());
                extra.extend([key, time]);
            }
        }
        let chosen = patches && block.len() + extra.len() <= 340;
        flags.push(chosen);
        if chosen {
            block[11] = 1;
            block.extend(extra);
        }
        let len = block.len() as u16;
        block[..2].copy_from_slice(&len.to_le_bytes());
        out.extend(block);
        pack += part.packs[0].len() as u32;
        routes += part.routes.len() as u32;
    }
    require(
        flags.len() == wire::GROUP && docs.next().is_none(),
        "wrong directory coverage",
    )?;
    Ok((out, flags))
}
