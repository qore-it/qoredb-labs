//! Verified frame reads: catch-up, atomic publication, paused indexing and damage.
mod admission;
mod answers;
mod backfill;
mod cache;
mod code;
mod control;
mod damage;
mod fixture;
mod mirror;
mod pause;
mod pool;
mod portable;
mod publish;
mod status;

use super::super::{Result, Run, check};
use fixture::Fixture;

pub(in crate::check_store) use cache::CHECKS as TIER_CACHE_CHECKS;
pub(in crate::check_store) use code::CHECKS as CODE_CHECKS;
pub(in crate::check_store) use mirror::CHECKS as MIRROR_CHECKS;
pub(in crate::check_store) use pool::{CHECKS as POOL_CHECKS, DONOR_CHECKS};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "tier.frame_admission",
    "tier.frame_control",
    "tier.frame_backfill",
    "tier.frame_publish",
    "tier.frame_paused",
    "tier.frame_answers",
    "tier.frame_portable",
    "tier.frame_damage",
];

struct Facts<'a> {
    control: &'a control::Control,
    published: &'a publish::Published,
    paused: &'a pause::Paused,
    answers: &'a answers::Answers,
    portable: &'a portable::Portable,
}

pub(super) fn exercise(r: &mut Run<'_>) -> Result<()> {
    let f = check(
        r,
        "tier.frame_admission",
        "readiness echoed whole and frame; the existing tier schemas stayed flat",
        |run| {
            let f = Fixture::create(run)?;
            admission::exercise(run, &f)?;
            Ok(f)
        },
    )?;
    let control = check(
        r,
        "tier.frame_control",
        "whole reads never extended coverage and the local store counted nothing",
        |run| control::exercise(run, &f),
    )?;
    let filled = check(
        r,
        "tier.frame_backfill",
        "frame mode built the missing proofs one object at a time through a kill",
        |run| backfill::exercise(run, &f),
    )?;
    let published = check(
        r,
        "tier.frame_publish",
        "new transfers published their proofs atomically over a caught-up prefix",
        |run| publish::exercise(run, &f),
    )?;
    let paused = check(
        r,
        "tier.frame_paused",
        "a paused binding kept its index and read covered and uncovered positions exactly",
        |run| pause::exercise(run, &f, &filled),
    )?;
    let answers = check(
        r,
        "tier.frame_answers",
        "points, inherited branches, retries and feeds agreed with replay",
        |run| answers::exercise(run, &f, &filled),
    )?;
    let portable = check(
        r,
        "tier.frame_portable",
        "a portable backup materialized the checked proofs and restored without a tier",
        |run| portable::exercise(run, &f, &filled),
    )?;
    let facts = Facts {
        control: &control,
        published: &published,
        paused: &paused,
        answers: &answers,
        portable: &portable,
    };
    let observation = check(
        r,
        "tier.frame_damage",
        "damaged selected bytes failed closed while a sibling range stayed isolated",
        |run| damage::exercise(run, &f, &filled, &facts),
    )?;
    r.session.tier_read = Some(observation);
    cache::exercise(r, &f, &filled)?;
    mirror::exercise(r, &f)?;
    pool::exercise(r, &f)?;
    super::super::compact::exercise(r)?;
    code::exercise(r, &f)?;
    super::super::packing::exercise(r)
}
