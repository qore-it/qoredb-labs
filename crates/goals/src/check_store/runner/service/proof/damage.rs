//! Damage a live copy after opening so bind-time checks cannot mask a skipped anchor.
use super::super::{Result, Run, ensure, invalid, tier};
use super::fixture::{self, Fixture};
use crate::bench_server::frame_inventory;
use crate::bench_server::protocol::{StoreId, TIER_READ_FRAME};
use crate::check_store::proofs::{HEAD, ROWS};
use std::path::Path;

pub(super) struct Damaged {
    pub damaged_refusals: u64,
    pub intact_matches: u64,
    pub fenced: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Damaged> {
    let (root, dir) = tier::duplicate(
        Path::new(&run.session.work),
        &f.planned,
        &f.dirs[3],
        "proof-damage",
    )?;
    let inv = frame_inventory::inspect(Path::new(&dir), StoreId(f.store), HEAD as usize)?;
    ensure(
        inv.objects.len() == 1
            && inv.frames.len() == ROWS
            && inv.frames[1].anchor == Some(1)
            && inv.frames[2].anchor.is_none(),
        "unexpected dependent version in damage probe",
    )?;
    let path = Path::new(&dir).join(&inv.objects[0].0);
    let mut bytes = std::fs::read(&path)?;
    let server = fixture::host(
        run,
        f,
        &root,
        &fixture::bind(&dir, None, TIER_READ_FRAME, true),
        "proof-damage.log",
    )?;
    let mut peer = server.connect()?;
    fixture::answer(&mut peer, f, 2)?;
    let before = fixture::counters(&mut peer, f)?;
    ensure(
        before.reuses == 1 && before.anchor_reads == 1,
        "missing shared lookup before damage",
    )?;
    bytes[inv.sizes[0].0 as usize / 2] ^= 0x40;
    std::fs::write(&path, bytes)?;
    fixture::answer(&mut peer, f, 3)?;
    let after = fixture::counters(&mut peer, f)?;
    ensure(
        after.anchor_reads == 1 && after.frame_reads == 3 && after.catalog_lookups == 2,
        "the intact sibling did not use its own sparse proof",
    )?;
    let error = peer
        .rpc(fixture::question(f, 2))
        .err()
        .ok_or_else(|| invalid("a damaged anchor was served"))?;
    ensure(
        error
            .to_string()
            .contains("service error corrupt: corrupt store: tier frame checksum mismatch"),
        &format!("unexpected damaged anchor refusal: {error}"),
    )?;
    drop(peer);
    server.expect_fenced(run)?;
    Ok(Damaged {
        damaged_refusals: 1,
        intact_matches: 1,
        fenced: 1,
    })
}
