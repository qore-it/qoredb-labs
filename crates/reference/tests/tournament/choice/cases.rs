use std::path::Path;

use qoredb::VersionId;
use qoredb::handoff::branches::{
    Action as BranchAction, Delivery, Document, Edit, Error as BranchError, Request, Rule, Select,
};
use qoredb::quorum::{Answer, Batch, Command, Failure, Mode, Read, Verdict};
use qoredb_reference::{checked, local::Local, view};

use super::harness::{
    begin_write, changed_body, check_historical_denied, check_prefix_reply, copy_tree, feed_pages,
    next_mask, old_feed, revoked_feed, tree_digest, unseen_payload,
};
use super::{
    ACTOR, BRANCH, CHOICE_ID, CHOICE_TIME, Copies, DENIED_ID, Kind, Outcome, PREFIX_SLOT,
    REVOKE_ID, Record, Snapshot, TARGET_KEY,
};

pub(super) struct Case<'a> {
    pub(super) root: &'a Path,
    pub(super) template: &'a Path,
    pub(super) snapshot: &'a Snapshot,
    pub(super) declared_a: &'a str,
    pub(super) declared_b: &'a str,
}

impl Case<'_> {
    pub(super) fn run(&self, kind: Kind, mask: u8, copies: &mut Copies) -> Result<Record, String> {
        let snapshot = self.snapshot;
        let case_dir = self.root.join(format!("{}-mask-{mask}", kind.name()));
        copy_tree(self.template, &case_dir, copies)?;
        if tree_digest(&case_dir)? != snapshot.template_digest {
            return Err("copied prefix is not byte-identical to the template".into());
        }
        let local = Local::open(&case_dir, snapshot.config, 2)?;
        local.isolate(mask)?;
        if local.head() != &snapshot.head {
            return Err(format!("reopen changed prefix head: {:?}", local.head()));
        }
        let before = local.traffic()?.unavailable;
        let reply = check_prefix_reply(local.service(), snapshot)?;
        if local.traffic()?.unavailable <= before {
            return Err("isolated voter was not exercised by pinned reads".into());
        }
        if feed_pages(local.service(), 1)? != snapshot.feed {
            return Err("prefix feed changed before divergence".into());
        }
        let payload = match kind {
            Kind::DeclaredA => self.declared_a.to_string(),
            Kind::DeclaredB => self.declared_b.to_string(),
            Kind::Unseen => unseen_payload(&reply, self.declared_a, self.declared_b, false)?,
            Kind::UnseenBit => unseen_payload(&reply, self.declared_a, self.declared_b, true)?,
            Kind::Revoked => self.declared_a.to_string(),
        };
        let outcome = match kind {
            Kind::Revoked => run_revoked(local, &case_dir, snapshot, mask, self.declared_a)?,
            _ => run_positive(local, &case_dir, snapshot, mask, &payload)?,
        };
        Ok(Record {
            kind,
            mask,
            reply,
            outcome,
            payload,
        })
    }
}

fn run_positive(
    mut local: Local,
    case_dir: &Path,
    snapshot: &Snapshot,
    mask: u8,
    payload: &str,
) -> Result<Outcome, String> {
    let changed_payload = changed_body(payload)?;
    let tx = begin_write(
        local.service(),
        CHOICE_ID,
        TARGET_KEY,
        CHOICE_TIME,
        payload,
        false,
    )?;
    let changed = begin_write(
        local.service(),
        CHOICE_ID,
        TARGET_KEY,
        CHOICE_TIME,
        &changed_payload,
        false,
    )?;
    if tx.id() != CHOICE_ID
        || tx.view() != &snapshot.view
        || changed.id() != CHOICE_ID
        || changed.view() != &snapshot.view
    {
        return Err("positive request did not hold actor, id, key or base fixed".into());
    }
    let before = local.traffic()?.unavailable;
    let first = checked(
        local
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&tx)),
    )?;
    if local.traffic()?.unavailable <= before {
        return Err("isolated voter was not exercised by certification".into());
    }
    // The first client ACK is set aside unused until after reopening.
    drop(local);

    let mut reopened = Local::open(case_dir, snapshot.config, 3)?;
    if reopened.voters()?.len() != 3 {
        return Err("reopened quorum did not recover the missing member".into());
    }
    let recovery_mask = next_mask(mask)?;
    if recovery_mask == mask {
        return Err("recovery mask was not a different voter".into());
    }
    reopened.isolate(recovery_mask)?;
    let head_before_retry = reopened.head().clone();
    if head_before_retry.slot != PREFIX_SLOT + 1 {
        return Err(format!("new write position changed: {head_before_retry:?}"));
    }
    let before_retry = reopened.traffic()?.unavailable;
    let retry = checked(
        reopened
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&tx)),
    )?;
    if reopened.traffic()?.unavailable <= before_retry {
        return Err("different isolated voter was not exercised on reopen retry".into());
    }
    if retry.reused != [true] || retry.outcomes != first.outcomes || first.reused != [false] {
        return Err(format!(
            "exact retry after reopen changed: {retry:?} vs {first:?}"
        ));
    }
    let decision = retry.outcomes.first().ok_or("retry had no outcome")?;
    let outcome = Outcome {
        verdict: decision.verdict,
        sequence: decision.receipt.sequence,
        events: decision.receipt.events,
    };
    if outcome.verdict != Verdict::Committed
        || outcome.sequence != PREFIX_SLOT + 1
        || outcome.events != 1
        || decision.receipt.store_id != snapshot.config.domain
    {
        return Err(format!("positive outcome altered: {decision:?}"));
    }
    if reopened.head() != &head_before_retry
        || reopened.head().slot != PREFIX_SLOT + 1
        || reopened.head().policy != snapshot.head.policy
    {
        return Err("exact retry changed head or policy".into());
    }

    let expected_doc = Document {
        key: TARGET_KEY,
        id: VersionId {
            transaction: PREFIX_SLOT + 1,
            ordinal: 0,
        },
        previous: Some(snapshot.prefix_doc.id),
        time: CHOICE_TIME,
        edit: Edit::Put(payload.to_string()),
    };
    let mut expected_feed = snapshot.feed.clone();
    expected_feed.push(Delivery {
        branch: BRANCH,
        position: PREFIX_SLOT + 1,
        request: CHOICE_ID,
        changes: vec![expected_doc.clone()],
    });
    if feed_pages(reopened.service(), 2)? != expected_feed {
        return Err("full new feed or positions changed after reopen".into());
    }
    let current = view(reopened.service(), ACTOR, BRANCH, None)?;
    let Answer::Point(latest) = checked(
        reopened
            .service()
            .read(ACTOR, Read::Point(current, TARGET_KEY, Select::Latest)),
    )?
    else {
        return Err("latest read returned another answer".into());
    };
    if latest.document.as_ref() != Some(&expected_doc) {
        return Err(format!("latest document changed: {:?}", latest.document));
    }
    check_prefix_reply(reopened.service(), snapshot)?;
    if old_feed(reopened.service(), &snapshot.view)? != snapshot.feed {
        return Err("old view feed changed after the write".into());
    }

    let refused: std::result::Result<Batch, Failure> = reopened
        .service_mut()
        .certify(Mode::Ordered, std::slice::from_ref(&changed));
    if !matches!(refused, Err(Failure::Rejected(BranchError::Mismatch))) {
        return Err(format!("changed-body same-id was not refused: {refused:?}"));
    }
    if reopened.head() != &head_before_retry || feed_pages(reopened.service(), 2)? != expected_feed
    {
        return Err("changed-body refusal changed head or feed".into());
    }
    Ok(outcome)
}

fn run_revoked(
    mut local: Local,
    case_dir: &Path,
    snapshot: &Snapshot,
    mask: u8,
    payload: &str,
) -> Result<Outcome, String> {
    let changed_payload = changed_body(payload)?;
    let declined = begin_write(
        local.service(),
        CHOICE_ID,
        TARGET_KEY,
        CHOICE_TIME,
        payload,
        false,
    )?;
    let changed = begin_write(
        local.service(),
        CHOICE_ID,
        TARGET_KEY,
        CHOICE_TIME,
        &changed_payload,
        false,
    )?;
    if declined.id() != CHOICE_ID
        || declined.view() != &snapshot.view
        || changed.id() != CHOICE_ID
        || changed.view() != &snapshot.view
    {
        return Err("revoked request did not share the positive request fields".into());
    }
    let command = Command {
        actor: ACTOR,
        request: Request {
            id: REVOKE_ID,
            base: snapshot.view.clone(),
            action: BranchAction::Policy(Rule::Deny(TARGET_KEY, true)),
        },
    };
    let before = local.traffic()?.unavailable;
    let revoke = checked(local.service_mut().commit(&command))?;
    if local.traffic()?.unavailable <= before {
        return Err("isolated voter was not exercised by revocation".into());
    }
    if revoke.sequence != PREFIX_SLOT + 1
        || revoke.events != 0
        || local.head().slot != PREFIX_SLOT + 1
        || local.head().policy != revoke.sequence
    {
        return Err(format!("revocation receipt or head changed: {revoke:?}"));
    }
    let redacted = revoked_feed(snapshot);
    if feed_pages(local.service(), 2)? != redacted {
        return Err("revocation appended a feed delivery".into());
    }
    let stale = local.service().read(
        ACTOR,
        Read::Point(snapshot.view.clone(), TARGET_KEY, Select::Latest),
    );
    if stale != Err(Failure::Rejected(BranchError::Stale)) {
        return Err(format!("old pinned view was not refused stale: {stale:?}"));
    }
    check_historical_denied(local.service(), snapshot, revoke.sequence)?;

    let before_decline = local.traffic()?.unavailable;
    let refusal = checked(
        local
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&declined)),
    )?;
    if local.traffic()?.unavailable <= before_decline {
        return Err("isolated voter was not exercised by refused certification".into());
    }
    let decision = refusal.outcomes.first().ok_or("refusal had no outcome")?;
    let outcome = Outcome {
        verdict: decision.verdict,
        sequence: decision.receipt.sequence,
        events: decision.receipt.events,
    };
    if refusal.outcomes.len() != 1
        || refusal.reused != [false]
        || outcome.verdict != Verdict::Policy
        || outcome.sequence != PREFIX_SLOT + 2
        || outcome.events != 0
        || decision.receipt.store_id != snapshot.config.domain
    {
        return Err(format!(
            "identical observation was not refused: {refusal:?}"
        ));
    }
    if local.head().slot != PREFIX_SLOT + 2 || local.head().policy != revoke.sequence {
        return Err("refused decision changed policy or position".into());
    }
    if feed_pages(local.service(), 2)? != redacted {
        return Err("refused decision published a body".into());
    }
    check_historical_denied(local.service(), snapshot, revoke.sequence)?;
    drop(local);

    let mut reopened = Local::open(case_dir, snapshot.config, 3)?;
    if reopened.voters()?.len() != 3 {
        return Err("revoked quorum did not recover the missing member".into());
    }
    let recovery_mask = next_mask(mask)?;
    if recovery_mask == mask {
        return Err("revoked recovery mask was not a different voter".into());
    }
    reopened.isolate(recovery_mask)?;
    let head_before_retry = reopened.head().clone();
    if head_before_retry.slot != PREFIX_SLOT + 2 || head_before_retry.policy != revoke.sequence {
        return Err(format!(
            "revocation reopen head changed: {head_before_retry:?}"
        ));
    }
    let before_retry = reopened.traffic()?.unavailable;
    let retry = checked(
        reopened
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&declined)),
    )?;
    if reopened.traffic()?.unavailable <= before_retry {
        return Err("different isolated voter was not exercised on revoked retry".into());
    }
    if retry.reused != [true] || retry.outcomes != refusal.outcomes {
        return Err(format!(
            "revoked exact retry changed: {retry:?} vs {refusal:?}"
        ));
    }
    if reopened.head() != &head_before_retry || feed_pages(reopened.service(), 2)? != redacted {
        return Err("revoked exact retry changed head or feed".into());
    }
    let changed_refusal: std::result::Result<Batch, Failure> = reopened
        .service_mut()
        .certify(Mode::Ordered, std::slice::from_ref(&changed));
    if !matches!(
        changed_refusal,
        Err(Failure::Rejected(BranchError::Mismatch))
    ) {
        return Err(format!(
            "revoked changed-body same-id was not refused: {changed_refusal:?}"
        ));
    }
    let fresh = begin_write(
        reopened.service(),
        DENIED_ID,
        TARGET_KEY,
        CHOICE_TIME,
        payload,
        false,
    )?;
    let denied: std::result::Result<Batch, Failure> = reopened
        .service_mut()
        .certify(Mode::Ordered, std::slice::from_ref(&fresh));
    if !matches!(denied, Err(Failure::Rejected(BranchError::Forbidden))) {
        return Err(format!("fresh denied write was not refused: {denied:?}"));
    }
    if reopened.head() != &head_before_retry || feed_pages(reopened.service(), 2)? != redacted {
        return Err("refused writes changed head or feed".into());
    }
    check_historical_denied(reopened.service(), snapshot, revoke.sequence)?;
    Ok(outcome)
}
