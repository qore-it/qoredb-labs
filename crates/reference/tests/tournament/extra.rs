//! Real dependent-choice and stale-policy challenges for tournament tests.

use qoredb::{
    VersionId,
    handoff::branches::{Action as BranchAction, Delivery, Document, Edit, Request, Rule, Select},
    quorum::{Answer, Command, Mode, Read, Verdict},
};
use qoredb_reference::{checked, local::Local, view};

use super::support::{KEYS, feed};

pub fn dependent_choice(present: bool, variant: usize) -> Result<(), String> {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let db = root.path().join("db");
    let mut local = Local::create(&db, [10, 20, 30])?;
    let seed_key = KEYS[0];
    let seed_payload = format!("dependent-seed-v{variant}");
    let mut expected = vec![];
    let head_before = if present {
        let leader = local.service_mut();
        let mut seed = checked(leader.begin(0, 0, 200))?;
        checked(seed.insert(seed_key, 4, &seed_payload))?;
        let batch = checked(leader.certify(Mode::Ordered, std::slice::from_ref(&seed)))?;
        if batch.outcomes.len() != 1 || batch.outcomes[0].verdict != Verdict::Committed {
            return Err("dependent seed did not commit".into());
        }
        expected.push(Delivery {
            branch: 0,
            position: 1,
            request: 200,
            changes: vec![Document {
                key: seed_key,
                id: VersionId {
                    transaction: 1,
                    ordinal: 0,
                },
                previous: None,
                time: 4,
                edit: Edit::Put(seed_payload.clone()),
            }],
        });
        1u64
    } else {
        0u64
    };

    let leader = local.service();
    let cut = view(leader, 0, 0, None)?;
    let Answer::Point(observed) =
        checked(leader.read(0, Read::Point(cut.clone(), seed_key, Select::Effective(5))))?
    else {
        return Err("dependent read returned another answer".into());
    };
    if observed.document.is_some() != present {
        return Err(format!(
            "dependent read presence {} != expected {present}",
            observed.document.is_some()
        ));
    }
    let (chosen_key, chosen_time, chosen_payload) = match &observed.document {
        Some(doc) => (
            KEYS[3],
            doc.time + 1,
            format!("dependent-present-time{}-v{variant}", doc.time),
        ),
        None => (KEYS[0], 5, format!("dependent-absent-v{variant}")),
    };

    let leader = local.service_mut();
    let mut second = checked(leader.begin(0, 0, 201))?;
    checked(second.insert(chosen_key, chosen_time, &chosen_payload))?;
    let batch = checked(leader.certify(Mode::Ordered, std::slice::from_ref(&second)))?;
    let position = head_before + 1;
    if batch.outcomes.len() != 1
        || batch.outcomes[0].verdict != Verdict::Committed
        || batch.outcomes[0].receipt.sequence != position
        || batch.outcomes[0].receipt.events != 1
        || local.head().slot != position
    {
        return Err(format!("dependent request outcome changed: {batch:?}"));
    }
    let dependent_doc = Document {
        key: chosen_key,
        id: VersionId {
            transaction: position,
            ordinal: 0,
        },
        previous: None,
        time: chosen_time,
        edit: Edit::Put(chosen_payload.clone()),
    };
    expected.push(Delivery {
        branch: 0,
        position,
        request: 201,
        changes: vec![dependent_doc.clone()],
    });
    let got_feed = feed(local.service())?;
    if got_feed != expected {
        return Err(format!(
            "dependent feed {got_feed:?} != expected {expected:?}"
        ));
    }
    let final_cut = view(local.service(), 0, 0, None)?;
    let Answer::Point(final_point) = checked(
        local
            .service()
            .read(0, Read::Point(final_cut, chosen_key, Select::Latest)),
    )?
    else {
        return Err("dependent final point returned another answer".into());
    };
    if final_point.document.as_ref() != Some(&dependent_doc) {
        return Err(format!(
            "dependent final document {:?} != {:?}",
            final_point.document,
            Some(&dependent_doc)
        ));
    }

    let config = local.config();
    let saved = batch.outcomes.clone();
    drop(local);
    let mut reopened = Local::open(&db, config, 2)?;
    let retry = checked(
        reopened
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&second)),
    )?;
    if retry.reused != vec![true] || retry.outcomes.as_slice() != saved.as_slice() {
        return Err(format!("dependent retry after reopen changed: {retry:?}"));
    }
    if reopened.head().slot != position || feed(reopened.service())? != expected {
        return Err("dependent reopen changed head or feed".into());
    }
    Ok(())
}

pub fn stale_policy_challenge() -> Result<(), String> {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let db = root.path().join("db");
    let mut local = Local::create(&db, [10, 20, 30])?;
    let ticket = {
        let leader = local.service_mut();
        let mut ticket = checked(leader.begin(0, 0, 300))?;
        let point = checked(leader.point(&mut ticket, KEYS[3], Select::Latest))?;
        if point.document.is_some() {
            return Err("stale policy request observed a genesis point".into());
        }
        checked(ticket.put(KEYS[3], 5, "stale-policy-write"))?;
        ticket
    };
    let base = view(local.service(), 0, 0, None)?;
    let command = Command {
        actor: 0,
        request: Request {
            id: 301,
            base,
            action: BranchAction::Policy(Rule::Deny(KEYS[3], true)),
        },
    };
    let receipt = checked(local.service_mut().commit(&command))?;
    if receipt.sequence != 1 || receipt.events != 0 || local.head().policy == 0 {
        return Err(format!(
            "policy change did not advance stale policy state: {receipt:?}"
        ));
    }
    let batch = checked(
        local
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&ticket)),
    )?;
    if batch.outcomes.len() != 1
        || batch.outcomes[0].verdict != Verdict::Policy
        || batch.outcomes[0].receipt.sequence != 2
        || batch.outcomes[0].receipt.events != 0
        || local.head().slot != 2
    {
        return Err(format!(
            "stale policy request was not refused exactly: {batch:?}"
        ));
    }
    let retry = checked(
        local
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&ticket)),
    )?;
    if retry.reused != vec![true] || retry.outcomes.as_slice() != batch.outcomes.as_slice() {
        return Err("stale policy exact retry changed".into());
    }
    if local.head().slot != 2 {
        return Err("stale policy retry moved head".into());
    }
    let cut = view(local.service(), 0, 0, None)?;
    match checked(
        local
            .service()
            .read(0, Read::Point(cut, KEYS[3], Select::Latest)),
    ) {
        Ok(Answer::Point(point)) => {
            if let Some(doc) = point.document
                && !matches!(doc.edit, Edit::Denied | Edit::Erased)
            {
                return Err(format!("stale policy write became visible: {doc:?}"));
            }
        }
        Ok(_) => return Err("stale policy point returned another answer".into()),
        Err(_) => {}
    }
    Ok(())
}
