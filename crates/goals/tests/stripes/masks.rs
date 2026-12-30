//! Arrival-mask analysis for striped votes at three sites.

use super::model::{QUORUM, SITES};
use serde::Serialize;

pub fn bits(bits: u32, site: usize, stripe: usize, stripes: usize) -> bool {
    (bits >> (site * stripes + stripe)) & 1 != 0
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct FullAnalysis {
    pub stripes: usize,
    pub nonempty: usize,
    pub all_stripe_quorums: bool,
    pub stripe_quorum_count: usize,
    pub fragment_union: bool,
    pub committed_union: bool,
    pub complete_sites: u8,
    pub complete_voters: usize,
    pub quorum_without_two_voters: bool,
    pub union_without_full_site: bool,
}

pub fn analyze_full(bits_value: u32, stripes: usize) -> FullAnalysis {
    let mut nonempty = 0;
    let mut quorums = 0;
    let mut fragment_union = true;
    for stripe in 0..stripes {
        let mut count = 0;
        for site in 0..SITES {
            count += usize::from(bits(bits_value, site, stripe, stripes));
        }
        nonempty += usize::from(count > 0);
        if count >= QUORUM {
            quorums += 1;
        }
        fragment_union &= count > 0;
    }
    let mut complete_sites = 0u8;
    for site in 0..SITES {
        if (0..stripes).all(|stripe| bits(bits_value, site, stripe, stripes)) {
            complete_sites |= 1 << site;
        }
    }
    let complete_voters = complete_sites.count_ones() as usize;
    let all_stripe_quorums = quorums == stripes;
    FullAnalysis {
        stripes,
        nonempty,
        all_stripe_quorums,
        stripe_quorum_count: quorums,
        fragment_union,
        committed_union: all_stripe_quorums,
        complete_sites,
        complete_voters,
        quorum_without_two_voters: all_stripe_quorums && complete_voters < 2,
        union_without_full_site: fragment_union && complete_voters == 0,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct PairAnalysis {
    pub lost: usize,
    pub complete_survivors: u8,
    pub complete_voters: usize,
    pub survivor_union: bool,
    pub survivor_quorum: bool,
    pub union_without_full_site: bool,
    pub original_all_quorum: bool,
}

pub fn analyze_pair(bits_value: u32, stripes: usize, lost: usize) -> PairAnalysis {
    let survivors = (0..SITES).filter(|&site| site != lost).collect::<Vec<_>>();
    let mut complete = 0u8;
    for &site in &survivors {
        if (0..stripes).all(|stripe| bits(bits_value, site, stripe, stripes)) {
            complete |= 1 << site;
        }
    }
    let survivor_union = (0..stripes).all(|stripe| {
        survivors
            .iter()
            .any(|&site| bits(bits_value, site, stripe, stripes))
    });
    let survivor_quorum = (0..stripes).all(|stripe| {
        survivors
            .iter()
            .all(|&site| bits(bits_value, site, stripe, stripes))
    });
    let original = analyze_full(bits_value, stripes);
    PairAnalysis {
        lost,
        complete_survivors: complete,
        complete_voters: complete.count_ones() as usize,
        survivor_union,
        survivor_quorum,
        union_without_full_site: survivor_union && complete == 0,
        original_all_quorum: original.all_stripe_quorums,
    }
}
