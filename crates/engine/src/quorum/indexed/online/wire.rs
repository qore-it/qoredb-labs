//! Write verified Edit tokens directly into a normal peer response.
use super::fields::{Pick, Selected};
use super::*;
use std::fmt::Write;

fn start(packet: &Packet, kind: &str, v: &View, size: usize) -> Result<String> {
    let mut out = String::with_capacity(size);
    write!(out,"{{\"member\":{},\"config\":{},\"term\":{},\"value\":{{\"Ok\":{{\"Answer\":{{\"{}\":{{\"view\":{}",
        packet.member,encode(&packet.config)?,packet.term,kind,encode(v)?).map_err(|_|Failure::Limit)?;
    Ok(out)
}

fn append(out: &mut String, pick: &Pick<'_>) -> Result<()> {
    write!(out,"{{\"key\":{},\"id\":{{\"transaction\":{},\"ordinal\":{}}},\"previous\":null,\"time\":{},\"edit\":{}}}",
        pick.key,pick.id.transaction,pick.id.ordinal,pick.time,pick.raw).map_err(|_|Failure::Limit)
}

impl Live {
    pub(in crate::quorum) fn point_wire(
        &mut self,
        packet: &Packet,
        v: &View,
        key: u8,
        sel: Select,
    ) -> Result<(String, Instant)> {
        let Selected::One(pick) = self.field_point(v, key, sel)? else {
            return Err(Failure::Corrupt);
        };
        let selected = Instant::now();
        let mut out = start(packet, "Point", v, 2048)?;
        write!(
            out,
            ",\"key\":{key},\"select\":{},\"document\":",
            encode(&sel)?
        )
        .map_err(|_| Failure::Limit)?;
        if let Some(pick) = pick {
            append(&mut out, &pick)?;
        } else {
            out.push_str("null");
        }
        out.push_str("}}}}}");
        Ok((out, selected))
    }

    pub(in crate::quorum) fn follow_wire(
        &mut self,
        packet: &Packet,
        prior: &View,
        next: &View,
    ) -> Result<(String, Instant)> {
        let Selected::Many(groups) = self.field_follow(prior, next)? else {
            return Err(Failure::Corrupt);
        };
        let selected = Instant::now();
        let mut out = start(packet, "Feed", next, 8 * PAGE)?;
        out.push_str(",\"query\":null,\"items\":[");
        for (i, g) in groups.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write!(
                out,
                "{{\"branch\":0,\"position\":{},\"request\":{},\"changes\":[",
                g.position, g.request
            )
            .map_err(|_| Failure::Limit)?;
            for (j, pick) in g.edits.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                append(&mut out, pick)?;
            }
            out.push_str("]}");
        }
        out.push_str("],\"next\":null}}}}}");
        Ok((out, selected))
    }
}
