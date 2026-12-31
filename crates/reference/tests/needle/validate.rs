//! Independent validation of Needle proposals against real authority and selected state.
use super::codec::Capsule;
use super::derive::derive;
use super::fold;
use super::format::{
    Answer, FileKind, MembershipPage, PageKind, Result, RouteFile, RuleFile, Suffix, need,
    suffix_of,
};
use super::gate::{Gate, Meter};
use super::route::{Kind, NewFile, Proposal, answer_inputs};
use super::store::{Phase, Store};

fn file_of(proposal: &Proposal, kind: FileKind) -> Result<&NewFile> {
    let mut found = None;
    for file in &proposal.new_files {
        if file.kind == kind {
            need(found.replace(file).is_none(), "file-set")?;
        }
    }
    found.ok_or("file-set")
}

// Independent of the publisher's binary search and one-pass walk.
fn target(route: &RouteFile, rules: &RuleFile, key: &Suffix) -> Result<u32> {
    let mut at = route
        .base
        .iter()
        .rev()
        .find(|p| p.cut <= *key)
        .unwrap_or(&route.base[0])
        .page
        .id;
    for _ in 0..=rules.rules.len() {
        match rules
            .rules
            .iter()
            .find(|r| r.source == at && r.matches(key))
        {
            Some(r) => at = r.dest,
            None => return Ok(at),
        }
    }
    Err("edge cap")
}

fn input_page(proposal: &Proposal, answers: &[Answer]) -> Result<()> {
    let raw = &file_of(proposal, FileKind::Page)?.raw;
    let page = MembershipPage::decode(raw.as_slice().try_into().map_err(|_| "wrong-page")?)?;
    let kind = if proposal.kind == Kind::Bootstrap {
        PageKind::Base
    } else {
        PageKind::Pack
    };
    need(
        page.kind == kind && page.arena == proposal.arena && page.slots.len() == answers.len(),
        "wrong-page",
    )?;
    for (a, &pos) in answers.iter().zip(&proposal.ordinals) {
        need(page.find(&suffix_of(&a.name)) == Some(pos), "wrong-page")?;
    }
    Ok(())
}

fn candidate_append_checks(
    store: &Store,
    gate: &Gate,
    proposal: &Proposal,
    answers: &[Answer],
    m: &mut Meter,
) -> Result<()> {
    let old_pin = gate.route_pin(proposal.arena).ok_or("missing route")?;
    let old_route = store.read_route(proposal.arena, &old_pin, Phase::Validation, m)?;
    let old_rules = store.read_rule(proposal.arena, &old_route, Phase::Validation, m)?;
    let rule_file = file_of(proposal, FileKind::Rule)?;
    let route_file = file_of(proposal, FileKind::Route)?;
    let candidate_rules = RuleFile::decode(&rule_file.raw)?;
    let candidate_route = RouteFile::decode(&route_file.raw)?;
    need(candidate_rules.arena == proposal.arena, "rule-arena")?;
    need(
        candidate_rules.rules.len() >= old_rules.rules.len(),
        "priority",
    )?;
    need(
        candidate_rules.rules[..old_rules.rules.len()] == old_rules.rules[..],
        "priority",
    )?;
    need(
        candidate_route.base == old_route.base
            && candidate_route.packs.len() >= old_route.packs.len()
            && candidate_route.packs[..old_route.packs.len()] == old_route.packs[..],
        "wrong-route",
    )?;
    let new_rules = &candidate_rules.rules[old_rules.rules.len()..];
    need(new_rules.len() == answers.len(), "rule-count")?;
    let dest = candidate_route
        .packs
        .last()
        .map(|p| p.id)
        .ok_or("rule-dest")?;
    need(
        old_route.page_ref(dest).is_none()
            && candidate_route.packs.len() == old_route.packs.len() + 1,
        "rule-dest",
    )?;
    for (rule, answer) in new_rules.iter().zip(answers) {
        rule.validate()?;
        need(rule.dest == dest, "rule-dest")?;
        let key = suffix_of(&answer.name);
        need(
            target(&old_route, &old_rules, &key)? == rule.source,
            "wrong-source",
        )?;
        let (source_ref, source_kind) = old_route.page_ref(rule.source).ok_or("rule-source")?;
        let source = store.read_page(
            proposal.arena,
            &source_ref,
            source_kind,
            Phase::Validation,
            m,
        )?;
        need(!source.matches(rule), "diverted-member")?;
        need(
            rule.matches(&key) && target(&candidate_route, &candidate_rules, &key)? == dest,
            "wrong-rules",
        )?;
    }
    Ok(())
}

pub(super) fn compare_expected(proposal: &Proposal, expected: &Proposal) -> Result<()> {
    need(proposal.kind == expected.kind, "wrong-kind")?;
    need(proposal.arena == expected.arena, "wrong-arena")?;
    need(
        proposal.answers == expected.answers && proposal.ordinals == expected.ordinals,
        "wrong-input",
    )?;
    need(proposal.old_files == expected.old_files, "wrong-old")?;
    need(proposal.stats == expected.stats, "wrong-stats")?;
    need(
        proposal.new_files.len() == expected.new_files.len(),
        "file-set",
    )?;
    for want in &expected.new_files {
        let got = proposal
            .new_files
            .iter()
            .find(|f| f.kind == want.kind && f.pin.name == want.pin.name)
            .ok_or("file-set")?;
        if got.pin != want.pin || got.raw != want.raw {
            return Err(match want.kind {
                FileKind::Page => "wrong-page",
                FileKind::Rule => "wrong-rules",
                FileKind::Route => "wrong-route",
            });
        }
    }
    need(proposal.new_route == expected.new_route, "wrong-route")?;
    need(proposal.tape.len() == expected.tape.len(), "wrong-tape")?;
    for (got, want) in proposal.tape.iter().zip(expected.tape.iter()) {
        need(
            got.ordinal == want.ordinal && got.record == want.record && got.seal == want.seal,
            "wrong-tape",
        )?;
    }
    Ok(())
}

pub fn validate_proposal(
    store: &Store,
    gate: &Gate,
    proposal: &Proposal,
    authoritative: &[Capsule],
    m: &mut Meter,
) -> Result<()> {
    need(proposal.policy == gate.policy(), "old-proposal")?;
    need(
        proposal.base_generation == gate.generation(),
        "old-proposal",
    )?;
    need(
        proposal.generation == gate.next_generation()?,
        "wrong-generation",
    )?;
    if proposal.kind == Kind::Fold {
        need(authoritative.is_empty(), "wrong-input")?;
        return fold::validate_fold(store, gate, proposal, m);
    }
    let (arena, answers, ordinals) = answer_inputs(authoritative, gate)?;
    need(proposal.arena == arena, "wrong-arena")?;
    need(
        proposal.answers == answers && proposal.ordinals == ordinals,
        "wrong-input",
    )?;
    input_page(proposal, &answers)?;
    if proposal.kind == Kind::Append {
        candidate_append_checks(store, gate, proposal, &answers, m)?;
    }
    let expected = derive(
        store,
        gate,
        arena,
        &answers,
        &ordinals,
        Phase::Validation,
        m,
    )?;
    compare_expected(proposal, &expected)?;
    m.validation_sets += 1;
    m.validation_pages += expected
        .new_files
        .iter()
        .filter(|f| f.kind == FileKind::Page)
        .count() as u64;
    m.validation_rules += expected.stats.new_rules as u64;
    m.validation_members += expected.answers.len() as u64;
    Ok(())
}
