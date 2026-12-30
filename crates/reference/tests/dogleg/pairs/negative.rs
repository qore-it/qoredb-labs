//! Changed or missing evidence fails closed and never certifies a negative.
use super::bytes::{LineStore, Read, Sector, SourceStripes, access, build_store, generate_sources};
use super::{SECTOR_BYTES, SYMBOLS};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

fn parent_seal(parent: &Sector, child: &Sector) -> String {
    let mut input = Vec::with_capacity(2 * SECTOR_BYTES);
    input.extend_from_slice(parent);
    input.extend_from_slice(child);
    sha256_hex(&input)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Verdict {
    Valid,
    Unavailable,
    Refused,
}

fn evidence_verdict(
    parent: Option<&Read>,
    child: Option<&Read>,
    parent_ref: &Sector,
    child_ref: &Sector,
    seal: &str,
) -> Verdict {
    let (Some(parent), Some(child)) = (parent, child) else {
        return Verdict::Unavailable;
    };
    let parent_trusted = parent.bytes[..] == parent_ref[..];
    let child_trusted = child.bytes[..] == child_ref[..];
    let sealed = parent_seal(&parent.bytes, &child.bytes) == seal;
    if parent_trusted && child_trusted && sealed {
        Verdict::Valid
    } else {
        Verdict::Refused
    }
}

fn may_certify_negative(verdict: Verdict) -> bool {
    verdict == Verdict::Valid
}

#[derive(Clone, Copy)]
enum Cell {
    Parity(usize),
    Copy(usize, usize, usize),
}

fn read_cells(store: &LineStore, stripe: usize, symbol: usize, lost: u8) -> Vec<Cell> {
    let stored = &store.stripes[stripe];
    let pair = stored.spec.pairs[symbol];
    for copy in 0..2 {
        let pos = pair[copy];
        if lost & (1 << pos) == 0 && stored.copies[symbol][copy].is_some() {
            return vec![Cell::Copy(stripe, symbol, copy)];
        }
    }
    let mut cells = vec![Cell::Parity(stripe)];
    for other in 0..SYMBOLS {
        if other == symbol {
            continue;
        }
        for copy in 0..2 {
            let pos = stored.spec.pairs[other][copy];
            if lost & (1 << pos) == 0 && stored.copies[other][copy].is_some() {
                cells.push(Cell::Copy(stripe, other, copy));
                break;
            }
        }
    }
    cells
}

fn corrupt(store: &mut LineStore, cell: Cell) {
    match cell {
        Cell::Parity(stripe) => {
            let sector = store.stripes[stripe].parity.as_mut().expect("parity");
            sector[0] ^= 0xff;
        }
        Cell::Copy(stripe, symbol, copy) => {
            let sector = store.stripes[stripe].copies[symbol][copy]
                .as_mut()
                .expect("copy");
            sector[0] ^= 0xff;
        }
    }
}

fn remove(store: &mut LineStore, cell: Cell) {
    match cell {
        Cell::Parity(stripe) => store.stripes[stripe].parity = None,
        Cell::Copy(stripe, symbol, copy) => store.stripes[stripe].copies[symbol][copy] = None,
    }
}

fn remove_live_copies(store: &mut LineStore, stripe: usize, symbol: usize, lost: u8) {
    let pair = store.stripes[stripe].spec.pairs[symbol];
    for copy in 0..2 {
        if lost & (1 << pair[copy]) == 0 {
            store.stripes[stripe].copies[symbol][copy] = None;
        }
    }
}

pub(super) fn verify() -> Value {
    let sources: SourceStripes = generate_sources(0, 0);
    let base = build_store(&sources, 0, false);
    let parent_target = 0usize;
    let child_stripe = 1usize;
    let child_symbol = parent_target;
    let edge = base.stripes[0].spec.pairs[parent_target];
    let lost = (1u8 << edge[0]) | (1u8 << edge[1]);
    let parent_ref = sources[0][parent_target];
    let child_ref = sources[child_stripe][child_symbol];
    let seal = parent_seal(&parent_ref, &child_ref);

    let honest_parent = access(&base, 0, parent_target, lost).expect("parent bytes");
    let honest_child = access(&base, child_stripe, child_symbol, lost).expect("child bytes");
    assert_eq!(honest_parent.sectors, 3);
    assert_eq!(honest_child.sectors, 3);
    assert_eq!(honest_parent.bytes[..], parent_ref[..]);
    assert_eq!(honest_child.bytes[..], child_ref[..]);
    let honest = evidence_verdict(
        Some(&honest_parent),
        Some(&honest_child),
        &parent_ref,
        &child_ref,
        &seal,
    );
    assert_eq!(honest, Verdict::Valid);
    assert!(may_certify_negative(honest));

    let check = |case_store: &LineStore, expected: Verdict, c_stripe, c_symbol, c_lost| {
        let parent = access(case_store, 0, parent_target, c_lost);
        let child = access(case_store, c_stripe, c_symbol, c_lost);
        let verdict = evidence_verdict(
            parent.as_ref(),
            child.as_ref(),
            &parent_ref,
            &child_ref,
            &seal,
        );
        assert_eq!(verdict, expected);
        assert!(!may_certify_negative(verdict));
        let trusted = parent
            .as_ref()
            .is_some_and(|r| r.bytes[..] == parent_ref[..])
            && child.as_ref().is_some_and(|r| r.bytes[..] == child_ref[..]);
        let sealed = parent
            .as_ref()
            .zip(child.as_ref())
            .is_some_and(|(p, c)| parent_seal(&p.bytes, &c.bytes) == seal);
        assert!(!trusted);
        assert!(!sealed);
    };

    let mut changed_cases = 0u64;
    let mut missing_cases = 0u64;
    for cell in read_cells(&base, child_stripe, child_symbol, lost) {
        let mut changed = base.clone();
        corrupt(&mut changed, cell);
        check(&changed, Verdict::Refused, child_stripe, child_symbol, lost);
        changed_cases += 1;
        let mut missing = base.clone();
        remove(&mut missing, cell);
        check(
            &missing,
            Verdict::Unavailable,
            child_stripe,
            child_symbol,
            lost,
        );
        missing_cases += 1;
    }
    for cell in read_cells(&base, 0, parent_target, lost) {
        let mut changed = base.clone();
        corrupt(&mut changed, cell);
        check(&changed, Verdict::Refused, 0, parent_target, lost);
        changed_cases += 1;
        let mut missing = base.clone();
        remove(&mut missing, cell);
        check(&missing, Verdict::Unavailable, 0, parent_target, lost);
        missing_cases += 1;
    }
    let direct_cell = read_cells(&base, child_stripe, child_symbol, 0)[0];
    let mut changed = base.clone();
    corrupt(&mut changed, direct_cell);
    check(&changed, Verdict::Refused, child_stripe, child_symbol, 0);
    changed_cases += 1;
    let mut missing = base.clone();
    remove_live_copies(&mut missing, child_stripe, child_symbol, 0);
    check(
        &missing,
        Verdict::Unavailable,
        child_stripe,
        child_symbol,
        0,
    );
    missing_cases += 1;

    let parent_direct = read_cells(&base, 0, parent_target, 0)[0];
    let mut changed = base.clone();
    corrupt(&mut changed, parent_direct);
    check(&changed, Verdict::Refused, 0, parent_target, 0);
    changed_cases += 1;
    let mut missing = base.clone();
    remove_live_copies(&mut missing, 0, parent_target, 0);
    check(&missing, Verdict::Unavailable, 0, parent_target, 0);
    missing_cases += 1;

    assert_eq!(changed_cases, 8);
    assert_eq!(missing_cases, 8);
    json!({
        "full_byte_reference_checks": true,
        "parent_seal_checks": true,
        "changed_cases": changed_cases,
        "missing_cases": missing_cases,
        "changed_refused": changed_cases,
        "missing_unavailable": missing_cases,
        "changed_not_negative": true,
        "missing_not_negative": true,
        "trusted_reference_rejects_changed": true,
        "parent_seal_rejects_changed": true,
        "trusted_reference_rejects_missing": true,
        "parent_seal_rejects_missing": true,
        "no_lookup_oracle": true,
        "honest_valid": true
    })
}
