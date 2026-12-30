//! Deterministic 512 B sectors, exact byte reconstruction and fault controls.

use crate::gf16::{SITES, inverse};
use crate::model::{Graph, Plan, Role, Symbol, repair_plan, solve_coefficients, symbol_mask};
use std::collections::HashMap;

pub const SYMBOL_BYTES: usize = 512;

#[derive(Clone)]
pub struct SymbolBytes {
    pub source: Vec<[u8; SYMBOL_BYTES]>,
    pub parity: [u8; SYMBOL_BYTES],
}
impl SymbolBytes {
    pub fn generate(k: usize) -> Self {
        let mut source = Vec::with_capacity(k);
        for s in 0..k {
            let mut bytes = [0u8; SYMBOL_BYTES];
            for (o, b) in bytes.iter_mut().enumerate() {
                *b = ((s * 73 + o * 29 + s * o * 7 + 0x5a) % 251) as u8;
            }
            source.push(bytes);
        }
        let mut parity = [0u8; SYMBOL_BYTES];
        for symbol in &source {
            for (p, &b) in parity.iter_mut().zip(symbol.iter()) {
                *p ^= b;
            }
        }
        Self { source, parity }
    }
    pub fn get(&self, symbol: Symbol) -> &[u8; SYMBOL_BYTES] {
        match symbol {
            Symbol::Edge(e) => &self.source[e],
            Symbol::Parity => &self.parity,
        }
    }
}
pub struct ByteStats {
    pub ordered_loss_pairs: usize,
    pub read_sectors: usize,
    pub write_sectors: usize,
    pub target_checks: u64,
    pub parity_target_checks: u64,
}
fn stored_at_sites(
    graph: &Graph,
    symbols: &SymbolBytes,
    perm: &[u8; SITES],
) -> Vec<Vec<(Symbol, [u8; SYMBOL_BYTES])>> {
    let inv = inverse(perm);
    (0..SITES)
        .map(|site| {
            graph
                .stored_symbols(graph.role_at(inv[site] as usize))
                .into_iter()
                .map(|s| (s, *symbols.get(s)))
                .collect()
        })
        .collect()
}
fn fetch(
    stored: &[Vec<(Symbol, [u8; SYMBOL_BYTES])>],
    site: usize,
    symbol: Symbol,
) -> Option<[u8; SYMBOL_BYTES]> {
    stored[site]
        .iter()
        .find(|(s, _)| *s == symbol)
        .map(|(_, bytes)| *bytes)
}
pub fn verify_rotation_bytes(
    graph: &Graph,
    cache: &HashMap<(Role, Role), Plan>,
    symbols: &SymbolBytes,
    perm: &[u8; SITES],
) -> ByteStats {
    let inv = inverse(perm);
    let stored = stored_at_sites(graph, symbols, perm);
    let k = graph.k();
    let mut stats = ByteStats {
        ordered_loss_pairs: 0,
        read_sectors: 0,
        write_sectors: 0,
        target_checks: 0,
        parity_target_checks: 0,
    };
    for lost_pos in 0..SITES {
        for second_pos in 0..SITES {
            if lost_pos == second_pos {
                continue;
            }
            stats.ordered_loss_pairs += 1;
            let plan = &cache[&(
                graph.role_at(inv[lost_pos] as usize),
                graph.role_at(inv[second_pos] as usize),
            )];
            let selected: Vec<(u16, [u8; SYMBOL_BYTES])> = plan
                .read_copies
                .iter()
                .map(|copy| {
                    let helper = perm[copy.helper_pos] as usize;
                    assert_ne!(helper, lost_pos);
                    assert_ne!(helper, second_pos);
                    (
                        symbol_mask(copy.symbol, k),
                        fetch(&stored, helper, copy.symbol).expect("stored"),
                    )
                })
                .collect();
            let vectors: Vec<u16> = selected.iter().map(|&(m, _)| m).collect();
            for &target in &plan.targets {
                let coeff = solve_coefficients(&vectors, symbol_mask(target, k)).expect("span");
                let mut bytes = [0u8; SYMBOL_BYTES];
                for (i, (_, moved)) in selected.iter().enumerate() {
                    if coeff & (1u64 << i) != 0 {
                        for (slot, &byte) in bytes.iter_mut().zip(moved.iter()) {
                            *slot ^= byte;
                        }
                    }
                }
                assert_eq!(&bytes, symbols.get(target));
                stats.target_checks += 1;
                stats.parity_target_checks += matches!(target, Symbol::Parity) as u64;
            }
            stats.read_sectors += plan.reads;
            stats.write_sectors += plan.writes;
        }
    }
    stats
}
fn reconstruct(
    targets: &[Symbol],
    selected: &[(u16, Vec<u8>)],
    k: usize,
    symbols: &SymbolBytes,
) -> Vec<(Symbol, [u8; SYMBOL_BYTES])> {
    let vectors: Vec<u16> = selected.iter().map(|&(m, _)| m).collect();
    targets
        .iter()
        .map(|&target| {
            let coeff = solve_coefficients(&vectors, symbol_mask(target, k)).expect("span");
            let mut bytes = [0u8; SYMBOL_BYTES];
            for (i, (_, value)) in selected.iter().enumerate() {
                if coeff & (1u64 << i) != 0 {
                    for (slot, &byte) in bytes.iter_mut().zip(value.iter()) {
                        *slot ^= byte;
                    }
                }
            }
            assert_eq!(&bytes, symbols.get(target));
            (target, bytes)
        })
        .collect()
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FaultKind {
    Missing,
    Corrupt(usize),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fault {
    pub site: usize,
    pub symbol: Symbol,
    pub kind: FaultKind,
}
fn packet(
    graph: &Graph,
    symbols: &SymbolBytes,
    site: usize,
    symbol: Symbol,
    fault: Option<Fault>,
) -> Option<[u8; SYMBOL_BYTES]> {
    if !graph.stored_symbols(graph.role_at(site)).contains(&symbol) {
        return None;
    }
    let mut bytes = *symbols.get(symbol);
    if let Some(fault) = fault.filter(|f| f.site == site && f.symbol == symbol) {
        match fault.kind {
            FaultKind::Missing => return None,
            FaultKind::Corrupt(offset) => bytes[offset % SYMBOL_BYTES] ^= 0xff,
        }
    }
    (&bytes == symbols.get(symbol)).then_some(bytes)
}
fn read_alt(
    graph: &Graph,
    symbols: &SymbolBytes,
    lost: Role,
    second: Role,
    symbol: Symbol,
    fault: Option<Fault>,
    skip: Option<usize>,
) -> Option<(Vec<u8>, usize)> {
    let mut sites = match symbol {
        Symbol::Edge(e) => graph.available_endpoints(e, lost, second),
        Symbol::Parity if !matches!(lost, Role::Parity) && !matches!(second, Role::Parity) => {
            vec![graph.parity_site]
        }
        Symbol::Parity => Vec::new(),
    };
    if let Some(skip) = skip {
        sites.retain(|&site| site != skip);
    }
    let mut attempts = 0usize;
    for site in sites {
        attempts += 1;
        if let Some(bytes) = packet(graph, symbols, site, symbol, fault) {
            return Some((bytes.to_vec(), attempts));
        }
    }
    None
}
pub struct NegativeStats {
    pub cases: usize,
    pub recovered_fallback: usize,
    pub refused: usize,
    pub missing_cases: usize,
    pub corrupted_cases: usize,
    pub outside_contract_refused: usize,
    pub lost_parity_recovered: usize,
    pub verified_outputs: usize,
    pub fallback_attempts: usize,
}
pub fn negative_controls() -> NegativeStats {
    let graph = crate::layout::star_graph(3);
    let symbols = SymbolBytes::generate(3);
    let mut stats = NegativeStats {
        cases: 0,
        recovered_fallback: 0,
        refused: 0,
        missing_cases: 0,
        corrupted_cases: 0,
        outside_contract_refused: 0,
        lost_parity_recovered: 0,
        verified_outputs: 0,
        fallback_attempts: 0,
    };
    let mut recover_leaf = |fault: Fault| {
        let plan = repair_plan(&graph, Role::Vertex(1), Role::Empty).expect("leaf plan");
        assert!(packet(&graph, &symbols, 0, Symbol::Edge(0), Some(fault)).is_none());
        let mut selected = Vec::new();
        let mut attempts = 0usize;
        for symbol in std::iter::once(Symbol::Parity).chain([Symbol::Edge(1), Symbol::Edge(2)]) {
            let (bytes, count) = read_alt(
                &graph,
                &symbols,
                Role::Vertex(1),
                Role::Empty,
                symbol,
                Some(fault),
                None,
            )
            .expect("parity fallback reads");
            attempts += count;
            selected.push((symbol_mask(symbol, 3), bytes));
        }
        for (symbol, bytes) in reconstruct(&plan.targets, &selected, 3, &symbols) {
            assert_eq!(&bytes, symbols.get(symbol));
            stats.verified_outputs += 1;
        }
        stats.recovered_fallback += 1;
        stats.fallback_attempts += attempts;
    };
    recover_leaf(Fault {
        site: 0,
        symbol: Symbol::Edge(0),
        kind: FaultKind::Missing,
    });
    recover_leaf(Fault {
        site: 0,
        symbol: Symbol::Edge(0),
        kind: FaultKind::Corrupt(17),
    });
    stats.missing_cases += 1;
    stats.corrupted_cases += 1;
    let parity_plan = repair_plan(&graph, Role::Parity, Role::Empty).expect("parity plan");
    let chosen = parity_plan.read_copies.first().expect("copy");
    let fault = Fault {
        site: chosen.helper_pos,
        symbol: chosen.symbol,
        kind: FaultKind::Corrupt(3),
    };
    let Symbol::Edge(failed_edge) = chosen.symbol else {
        unreachable!()
    };
    let mut selected: Vec<(u16, Vec<u8>)> = (0..3)
        .filter(|&e| e != failed_edge)
        .map(|e| (symbol_mask(Symbol::Edge(e), 3), symbols.source[e].to_vec()))
        .collect();
    let (bytes, attempts) = read_alt(
        &graph,
        &symbols,
        Role::Parity,
        Role::Empty,
        chosen.symbol,
        Some(fault),
        Some(chosen.helper_pos),
    )
    .expect("alternate copy");
    selected.push((symbol_mask(chosen.symbol, 3), bytes));
    for (symbol, bytes) in reconstruct(&parity_plan.targets, &selected, 3, &symbols) {
        assert_eq!(&bytes, symbols.get(symbol));
        stats.verified_outputs += 1;
    }
    stats.recovered_fallback += 1;
    stats.lost_parity_recovered += 1;
    stats.fallback_attempts += attempts;
    stats.corrupted_cases += 1;
    assert!(
        read_alt(
            &graph,
            &symbols,
            Role::Vertex(1),
            Role::Parity,
            Symbol::Edge(0),
            Some(Fault {
                site: 0,
                symbol: Symbol::Edge(0),
                kind: FaultKind::Missing
            }),
            Some(0)
        )
        .is_none()
    );
    stats.refused += 1;
    stats.missing_cases += 1;
    let parity_site = graph.parity_site;
    let corrupt_parity = Fault {
        site: parity_site,
        symbol: Symbol::Parity,
        kind: FaultKind::Corrupt(9),
    };
    let missing_parity = Fault {
        site: parity_site,
        symbol: Symbol::Parity,
        kind: FaultKind::Missing,
    };
    assert!(
        packet(
            &graph,
            &symbols,
            parity_site,
            Symbol::Parity,
            Some(corrupt_parity)
        )
        .is_none()
    );
    assert!(
        packet(
            &graph,
            &symbols,
            parity_site,
            Symbol::Parity,
            Some(missing_parity)
        )
        .is_none()
    );
    stats.refused += 2;
    stats.corrupted_cases += 1;
    stats.missing_cases += 1;
    stats.outside_contract_refused += 1;
    stats.cases = stats.recovered_fallback + stats.refused;
    let plan = repair_plan(&graph, Role::Vertex(0), Role::Vertex(1)).expect("center plan");
    let selected: Vec<(u16, Vec<u8>)> = plan
        .read_copies
        .iter()
        .map(|c| {
            (
                symbol_mask(c.symbol, 3),
                packet(&graph, &symbols, c.helper_pos, c.symbol, None)
                    .expect("clean")
                    .to_vec(),
            )
        })
        .collect();
    for (symbol, bytes) in reconstruct(&plan.targets, &selected, 3, &symbols) {
        assert_eq!(&bytes, symbols.get(symbol));
        stats.verified_outputs += 1;
    }
    stats
}
