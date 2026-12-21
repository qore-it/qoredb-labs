//! Real continuing history, staged closed-store damage and replacement reopen checks.

use std::fs::{self, OpenOptions};
use std::io::{Read as _, Seek, SeekFrom, Write as _};
use std::path::Path;

use qoredb::VersionId;
use qoredb::handoff::branches::{Delivery, Document, Edit, Select};
use qoredb::quorum::{Answer, Mode, Read, Verdict};
use qoredb_reference::{checked, local::Local, view};

use super::super::harness::{
    begin_write, check_prefix_reply, copy_tree, feed_pages, next_mask, old_feed, pad,
};
use super::super::{ACTOR, BRANCH, Copies, PREFIX_SLOT, Snapshot, TARGET_KEY};
use super::handoff::{self, Inventory, Selector, SelectorStatus};
use super::{CONTINUE_BYTES, CONTINUE_ID, CONTINUE_TIME, Expected, REOPEN_TERM, WRITE_MASK};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Damage {
    CleanPublished,
    MissingLastFile,
    ChangedTrailingByte,
    ExtraByte,
    WrongGeneration,
    IncompletePublication,
    WrongSelectorPin,
    Unrelated,
    StalePrefix,
}

pub(super) const DAMAGES: [Damage; 9] = [
    Damage::CleanPublished,
    Damage::MissingLastFile,
    Damage::ChangedTrailingByte,
    Damage::ExtraByte,
    Damage::WrongGeneration,
    Damage::IncompletePublication,
    Damage::WrongSelectorPin,
    Damage::Unrelated,
    Damage::StalePrefix,
];

impl Damage {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::CleanPublished => "clean-published",
            Self::MissingLastFile => "missing-last-file",
            Self::ChangedTrailingByte => "changed-trailing-byte",
            Self::ExtraByte => "extra-unused-byte",
            Self::WrongGeneration => "wrong-generation",
            Self::IncompletePublication => "incomplete-publication",
            Self::WrongSelectorPin => "wrong-selector-pin",
            Self::Unrelated => "unrelated-store",
            Self::StalePrefix => "stale-prefix-store",
        }
    }

    pub(super) fn copy_complete_expected(self) -> bool {
        matches!(
            self,
            Self::CleanPublished
                | Self::WrongGeneration
                | Self::IncompletePublication
                | Self::WrongSelectorPin
        )
    }

    pub(super) fn publication_verified_expected(self) -> bool {
        self == Self::CleanPublished
    }

    pub(super) fn selector_matches(self, status: &SelectorStatus) -> bool {
        match self {
            Self::CleanPublished
            | Self::MissingLastFile
            | Self::ChangedTrailingByte
            | Self::ExtraByte => *status == SelectorStatus::Exact,
            Self::WrongGeneration => matches!(status, SelectorStatus::WrongGeneration { .. }),
            Self::IncompletePublication => *status == SelectorStatus::Missing,
            Self::WrongSelectorPin => {
                matches!(status, SelectorStatus::WrongBinding("selector inventory"))
            }
            Self::Unrelated => {
                matches!(
                    status,
                    SelectorStatus::WrongBinding("selector config/domain")
                )
            }
            Self::StalePrefix => matches!(status, SelectorStatus::WrongBinding("selector head")),
        }
    }
}

pub(super) struct Fixtures<'a> {
    pub(super) history: &'a Path,
    pub(super) expected: &'a Expected,
    pub(super) prefix_root: &'a Path,
    pub(super) prefix_selector: &'a Selector,
    pub(super) unrelated_root: &'a Path,
    pub(super) unrelated_selector: &'a Selector,
}

fn wrong_generation(base: &Selector) -> Selector {
    let mut out = base.clone();
    out.config.generation += 1;
    out
}

fn wrong_inventory(base: &Selector) -> Result<Selector, String> {
    let mut out = base.clone();
    let mut bytes = out.inventory.into_bytes();
    let first = bytes.first_mut().ok_or("empty selector inventory pin")?;
    *first = if *first == b'0' { b'1' } else { b'0' };
    out.inventory = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    Ok(out)
}

fn damage_trailing_byte(destination: &Path) -> Result<(), String> {
    let inventory = Inventory::capture(destination)?;
    let target = inventory
        .entries
        .iter()
        .find(|entry| entry.path.contains("/data/b/store.qdb"))
        .or_else(|| inventory.entries.iter().find(|entry| entry.bytes > 0))
        .ok_or("destination has no byte to change")?;
    let path = destination.join(&target.path);
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("open {}: {e}", path.display()))?;
    let offset = target.bytes.checked_sub(1).ok_or("empty target file")?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| e.to_string())?;
    let mut byte = [0u8];
    file.read_exact(&mut byte).map_err(|e| e.to_string())?;
    byte[0] ^= 0x5a;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| e.to_string())?;
    file.write_all(&byte).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())
}

pub(super) fn stage_destination(
    damage: Damage,
    destination: &Path,
    selector_path: &Path,
    fixtures: &Fixtures<'_>,
    copies: &mut Copies,
) -> Result<(), String> {
    let expected = fixtures.expected;
    let (source_root, selector) = match damage {
        Damage::Unrelated => (
            fixtures.unrelated_root,
            Some(fixtures.unrelated_selector.clone()),
        ),
        Damage::StalePrefix => (fixtures.prefix_root, Some(fixtures.prefix_selector.clone())),
        Damage::WrongGeneration => (fixtures.history, Some(wrong_generation(&expected.selector))),
        Damage::WrongSelectorPin => (fixtures.history, Some(wrong_inventory(&expected.selector)?)),
        Damage::IncompletePublication => (fixtures.history, None),
        _ => (fixtures.history, Some(expected.selector.clone())),
    };
    copy_tree(source_root, destination, copies)?;
    match damage {
        Damage::MissingLastFile => {
            let inventory = Inventory::capture(destination)?;
            let last = inventory
                .entries
                .last()
                .ok_or("empty destination inventory")?
                .path
                .clone();
            fs::remove_file(destination.join(last)).map_err(|e| e.to_string())?;
        }
        Damage::ChangedTrailingByte => damage_trailing_byte(destination)?,
        Damage::ExtraByte => {
            fs::write(destination.join("extra-unused-byte"), [0x5au8])
                .map_err(|e| e.to_string())?;
        }
        _ => {}
    }
    if let Some(selector) = selector {
        selector.write(selector_path)?;
    }
    Ok(())
}

pub(super) fn build_history(
    template: &Path,
    prefix: &Snapshot,
    history_root: &Path,
    copies: &mut Copies,
) -> Result<Expected, String> {
    copy_tree(template, history_root, copies)?;
    let payload = pad("custody-continuing-write-", CONTINUE_BYTES)?;
    let mut local = Local::open(history_root, prefix.config, 2)?;
    if local.head() != &prefix.head {
        return Err("copied prefix head changed".into());
    }
    local.isolate(WRITE_MASK)?;
    let before_reads = local.traffic()?.unavailable;
    let reply = check_prefix_reply(local.service(), prefix)?;
    if reply != prefix.point || feed_pages(local.service(), 1)? != prefix.feed {
        return Err("prefix reply or feed changed before continuing write".into());
    }
    if local.traffic()?.unavailable <= before_reads {
        return Err("isolated voter was not exercised before continuing write".into());
    }
    let tx = begin_write(
        local.service(),
        CONTINUE_ID,
        TARGET_KEY,
        CONTINUE_TIME,
        &payload,
        false,
    )?;
    if tx.id() != CONTINUE_ID || tx.view() != &prefix.view {
        return Err("continuing request did not hold intent or prefix view".into());
    }
    let before_certify = local.traffic()?.unavailable;
    let batch = checked(
        local
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&tx)),
    )?;
    if local.traffic()?.unavailable <= before_certify {
        return Err("isolated voter was not exercised by continuing write".into());
    }
    let decision = batch
        .outcomes
        .first()
        .ok_or("continuing write had no outcome")?;
    if batch.outcomes.len() != 1
        || batch.reused != [false]
        || decision.verdict != Verdict::Committed
        || decision.receipt.sequence != PREFIX_SLOT + 1
        || decision.receipt.events != 1
        || decision.receipt.store_id != prefix.config.domain
        || local.head().slot != PREFIX_SLOT + 1
        || local.head().policy != prefix.head.policy
    {
        return Err(format!("continuing outcome changed: {batch:?}"));
    }
    let document = Document {
        key: TARGET_KEY,
        id: VersionId {
            transaction: PREFIX_SLOT + 1,
            ordinal: 0,
        },
        previous: Some(prefix.prefix_doc.id),
        time: CONTINUE_TIME,
        edit: Edit::Put(payload),
    };
    let mut feed = prefix.feed.clone();
    feed.push(Delivery {
        branch: BRANCH,
        position: PREFIX_SLOT + 1,
        request: CONTINUE_ID,
        changes: vec![document.clone()],
    });
    if feed_pages(local.service(), 2)? != feed {
        return Err("continuing history feed changed".into());
    }
    let current_view = view(local.service(), ACTOR, BRANCH, None)?;
    if current_view.cut.through != PREFIX_SLOT + 1 || current_view.policy != prefix.head.policy {
        return Err(format!("continuing view changed: {current_view:?}"));
    }
    let Answer::Point(current_point) = checked(local.service().read(
        ACTOR,
        Read::Point(current_view.clone(), TARGET_KEY, Select::Latest),
    ))?
    else {
        return Err("continuing point read returned another answer".into());
    };
    if current_point.document.as_ref() != Some(&document) {
        return Err(format!(
            "continuing point changed: {:?}",
            current_point.document
        ));
    }
    check_prefix_reply(local.service(), prefix)?;
    if old_feed(local.service(), &prefix.view)? != prefix.feed {
        return Err("prefix historical feed changed after continuing write".into());
    }
    let head = local.head().clone();
    let decisions = batch.outcomes.clone();
    drop(local);

    handoff::freeze_tree(history_root)?;
    let inventory = Inventory::capture(history_root)?;
    let selector = Selector::derive(&prefix.config, &head, &inventory);
    Ok(Expected {
        prefix: prefix.clone(),
        config: prefix.config,
        head,
        view: current_view,
        point: current_point,
        feed,
        inventory,
        selector,
        intent: tx,
        decisions,
    })
}

pub(super) fn build_unrelated(root: &Path) -> Result<Selector, String> {
    let local = Local::create(root, [40, 50, 60])?;
    let config = local.config();
    let head = local.head().clone();
    drop(local);
    handoff::freeze_tree(root)?;
    let inventory = Inventory::capture(root)?;
    Ok(Selector::derive(&config, &head, &inventory))
}

pub(super) fn recheck_history(
    root: &Path,
    expected: &Expected,
    copies: &mut Copies,
    scratch: &Path,
    label: &str,
) -> Result<(), String> {
    if Inventory::capture(root)? != expected.inventory {
        return Err(format!("{label}: candidate changed before reopen"));
    }
    copy_tree(root, scratch, copies)?;
    if Inventory::capture(scratch)? != expected.inventory {
        return Err(format!("{label}: reopened copy changed inventory"));
    }
    let mut local = Local::open(scratch, expected.config, REOPEN_TERM)?;
    if local.head() != &expected.head {
        return Err(format!(
            "{label}: reopened head changed: {:?}",
            local.head()
        ));
    }
    if local.voters()?.len() != 3 {
        return Err(format!(
            "{label}: reopened quorum did not recover all members"
        ));
    }
    let mask = next_mask(WRITE_MASK)?;
    if mask == WRITE_MASK {
        return Err(format!("{label}: reopen mask did not change voter"));
    }
    local.isolate(mask)?;
    let before_reads = local.traffic()?.unavailable;
    let current_view = view(local.service(), ACTOR, BRANCH, None)?;
    if current_view != expected.view {
        return Err(format!("{label}: current view changed: {current_view:?}"));
    }
    let Answer::Point(current_point) = checked(local.service().read(
        ACTOR,
        Read::Point(current_view.clone(), TARGET_KEY, Select::Latest),
    ))?
    else {
        return Err(format!("{label}: current point returned another answer"));
    };
    if current_point != expected.point {
        return Err(format!(
            "{label}: current point changed: {:?}",
            current_point
        ));
    }
    let historical_view = view(local.service(), ACTOR, BRANCH, Some(PREFIX_SLOT))?;
    if historical_view != expected.prefix.view {
        return Err(format!(
            "{label}: historical view changed: {historical_view:?}"
        ));
    }
    let Answer::Point(historical_point) = checked(local.service().read(
        ACTOR,
        Read::Point(historical_view, TARGET_KEY, Select::Latest),
    ))?
    else {
        return Err(format!("{label}: historical point returned another answer"));
    };
    if historical_point != expected.prefix.point {
        return Err(format!(
            "{label}: historical point changed: {historical_point:?}"
        ));
    }
    if feed_pages(local.service(), 2)? != expected.feed {
        return Err(format!("{label}: full feed changed"));
    }
    if old_feed(local.service(), &expected.prefix.view)? != expected.prefix.feed {
        return Err(format!("{label}: historical feed changed"));
    }
    if local.traffic()?.unavailable <= before_reads {
        return Err(format!(
            "{label}: isolated voter was not exercised by reads"
        ));
    }
    let before_retry = local.traffic()?.unavailable;
    let retry = checked(
        local
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&expected.intent)),
    )?;
    if local.traffic()?.unavailable <= before_retry {
        return Err(format!(
            "{label}: different voter was not isolated on retry"
        ));
    }
    if retry.reused != [true] || retry.outcomes != expected.decisions {
        return Err(format!(
            "{label}: exact retry changed: {retry:?} vs {:?}",
            expected.decisions
        ));
    }
    if local.head() != &expected.head || feed_pages(local.service(), 2)? != expected.feed {
        return Err(format!("{label}: exact retry changed head or feed"));
    }
    Ok(())
}
