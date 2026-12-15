use super::super::super::{
    model::{self, Selection},
    process::sha256_file,
};
use super::local::{Local, Receipt};
use super::{Result, Run, ensure, path_string, support};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::path::Path;

fn inventory(
    r: &mut Run<'_>,
    root: &str,
    main: &Local,
    named: &[&Local],
    decisions: usize,
) -> Result<Value> {
    let listing = r.cmd(vec!["branches".into(), root.into()])?.0;
    let entries = listing["items"]
        .as_array()
        .ok_or_else(|| GoalError::Invalid("missing branch list".into()))?;
    ensure(
        entries.len() == named.len() && listing.get("next") == Some(&Value::Null),
        "wrong branch count",
    )?;
    let main_status = r.cmd(vec!["status".into(), root.into()])?.0;
    let main_info = support::store_info(&main_status).map_err(GoalError::Invalid)?;
    let mut totals = (0u64, 0u64, main_info.stored_frame_bytes);
    let mut transactions = 0;
    for branch in std::iter::once(main).chain(named.iter().copied()) {
        let model = model::replay(&branch.plan, branch.plan.commits.len())?;
        let owned = model
            .versions
            .iter()
            .filter(|v| v.id.transaction > branch.inherited);
        let events = owned.clone().count() as u64;
        let bytes: u64 = owned
            .filter_map(|v| v.operation.payload())
            .map(|v| v.len() as u64)
            .sum();
        totals.0 += events;
        totals.1 += bytes;
        if branch.name == "main" {
            ensure(
                main_info.head == branch.head()
                    && main_info.events == events
                    && main_info.logical_payload_bytes == bytes,
                "main accounting changed",
            )?;
            continue;
        }
        transactions += branch.head() - branch.inherited;
        let row = entries
            .iter()
            .find(|entry| entry["name"] == branch.name)
            .ok_or_else(|| GoalError::Invalid("missing branch".into()))?;
        let frames = support::u64_of(row, "own_frame_bytes").map_err(GoalError::Invalid)?;
        ensure(
            frames > 0
                && row["own_events"] == events
                && row["own_payload_bytes"] == bytes
                && row["head"] == branch.head()
                && row["store_id"] == json!(r.store_id)
                && row["branch_id"] == json!(branch.id)
                && row["parent"] == branch.parent
                && row["depth"] == branch.depth
                && row["created"] == branch.created,
            "wrong branch metadata or local inventory",
        )?;
        totals.2 = totals
            .2
            .checked_add(frames)
            .ok_or_else(|| GoalError::Invalid("frame count overflow".into()))?;
    }
    let expected = json!({
        "store_id":r.store_id,"main_head":main.head(),"named_branches":named.len(),
        "branch_transactions":transactions,"branch_decisions":decisions,
        "events":totals.0,"logical_payload_bytes":totals.1,"stored_frame_bytes":totals.2
    });
    ensure(
        listing["inventory"] == expected,
        "inherited history was lost or double counted",
    )?;
    r.session.store_logical_bytes = Some(totals.1);
    r.session.stored_frame_bytes = Some(totals.2);
    Ok(listing)
}

pub(super) fn verify(
    r: &mut Run<'_>,
    root: &str,
    branches: [&Local; 4],
    receipts: &[Receipt],
) -> Result<String> {
    let main = branches[0];
    let work = Path::new(&r.session.work);
    let package = work.join("branch-backup");
    let restored = work.join("branch-restored");
    let pkg = path_string(&package)?;
    let copy = path_string(&restored)?;
    let before = inventory(r, root, main, &branches[1..], receipts.len())?;
    let saved = r.cmd(vec!["backup".into(), root.into(), pkg.clone()])?.0;
    let verified = r.cmd(vec!["verify".into(), pkg.clone()])?.0;
    let report = r.cmd(vec!["restore".into(), pkg, copy.clone()])?.0;
    let bytes = sha256_file(&r.store.join("store.qdb"))?;
    ensure(
        saved == verified
            && saved == report
            && saved["sha256"] == bytes.0
            && saved["physical_bytes"] == bytes.1
            && sha256_file(&package.join("store.qdb"))? == bytes
            && sha256_file(&restored.join("store.qdb"))? == bytes,
        "branch backup differs from source or restored bytes",
    )?;
    let after = inventory(r, &copy, main, &branches[1..], receipts.len())?;
    ensure(before == after, "restored branch inventory changed")?;
    for receipt in receipts {
        receipt.lookup(r, &copy)?;
        receipt.submit(r, &copy)?;
    }
    for branch in branches {
        branch.verify(r, &copy)?;
        branch.search(r, &copy, branch.head(), Selection::Latest)?;
    }
    for path in [root, &copy] {
        let progress = r
            .cmd(vec!["index".into(), path.into(), "--status".into()])?
            .0;
        let head = main.head();
        ensure(
            progress["through"] == head && progress["complete"] == true,
            "main index lost coverage",
        )?;
        let start = r.plan.commits.len() as u64;
        for (name, ack, pending) in [
            ("warehouse", start + 2, Some(start + 3)),
            ("invoices", start + 4, None),
        ] {
            let observed = r
                .cmd(vec!["subscription".into(), path.into(), name.into()])?
                .0;
            ensure(
                observed
                    == json!({"name":name,"store_id":r.store_id,"started_after":start,
                "head":head,"lag":head-ack,"acknowledged":ack,"pending_through":pending}),
                "branch operation changed a main subscription",
            )?;
        }
    }
    r.session.store_physical_bytes = Some(bytes.1);
    r.session.backup_physical_bytes = Some(bytes.1);
    r.session.branch_inventory = Some(before["inventory"].clone());
    Ok(copy)
}
