//! Helpers to build a validly re-sealed tampered residual proposal.
use super::codec::Capsule;
use super::format::{FileKind, FilePin, SLOT_BYTES, sha256};
use super::gate::{Gate, Meter, Writer};
use super::route::{Interrupt, Proposal, publish_proposal};
use super::store::Store;

pub(super) fn reject(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    proposal: &Proposal,
    capsule: &Capsule,
    m: &mut Meter,
) -> &'static str {
    let before = m.clone();
    let error = publish_proposal(
        store,
        gate,
        writer,
        proposal,
        std::slice::from_ref(capsule),
        Interrupt::None,
        m,
    )
    .unwrap_err();
    let delta = m.diff(&before);
    assert_eq!(
        (
            delta.pivot_write_bytes,
            delta.residual_write_bytes,
            delta.tape_write_bytes,
            delta.retired_bytes
        ),
        (0, 0, 0, 0)
    );
    assert!(!gate.dirty() && gate.staged().is_none());
    error
}

pub(super) fn update_residual(proposal: &mut Proposal, raw: Vec<u8>) {
    let file = proposal
        .new_files
        .iter_mut()
        .find(|file| file.file.kind == FileKind::Residual)
        .unwrap();
    let leaf = file.file.leaf;
    let generation = file.file.pin.generation;
    let name = file.file.pin.name.clone();
    let digest = sha256(&raw);
    let bytes = raw.len() as u64;
    file.file.pin = FilePin {
        generation,
        name,
        digest,
        bytes,
    };
    file.raw = raw;
    let pin = file.file.pin.clone();
    let count = if bytes >= 32 && (bytes as usize - 32).is_multiple_of(SLOT_BYTES) {
        let c = ((bytes as usize - 32) / SLOT_BYTES) as u8;
        if (1..=7).contains(&c) { Some(c) } else { None }
    } else {
        None
    };
    for route in &mut proposal.new_route {
        if route.id == leaf {
            route.residual_pin = Some(pin.clone());
            if let Some(c) = count {
                route.residual_count = c;
            }
        }
    }
}

pub(super) fn base_residual(proposal: &Proposal) -> Vec<u8> {
    proposal
        .new_files
        .iter()
        .find(|file| file.file.kind == FileKind::Residual)
        .unwrap()
        .raw
        .clone()
}
