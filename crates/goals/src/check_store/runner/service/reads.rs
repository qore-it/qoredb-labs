use super::{Local, Peer, Result, ensure};
use crate::check_store::model::{self, Selection};
use serde_json::{Value, json};

pub(super) fn points(client: &mut Peer, views: [&Local; 4]) -> Result<()> {
    for view in views {
        let head = view.head();
        let pin = view.cut(head);
        ensure(
            client.rpc(json!({"op":"pin","branch":view.name}))? == pin,
            "wrong remote head",
        )?;
        let model = model::replay(&view.plan, head as usize)?;
        for (entity, selector) in [
            ("/txn/order", Selection::Latest),
            ("/branch/item", Selection::EventTime(500)),
            ("/branch/main", Selection::Oldest),
        ] {
            let version = model::point(&model, head, entity, selector)?;
            let expected = version
                .as_ref()
                .map(|v| view.version(v))
                .unwrap_or(Value::Null);
            let actual = client.rpc(
                json!({"op":"point","cut":pin,"entity":entity,"selector":selector.canonical()}),
            )?;
            ensure(actual == expected, "remote point disagrees with replay")?;
        }
    }
    Ok(())
}

pub(super) fn changes(client: &mut Peer, other: &mut Peer, view: &Local) -> Result<()> {
    let model = model::replay(&view.plan, view.head() as usize)?;
    let mut chain = model::history(&model, view.head(), "/branch/item")?;
    chain.retain(|v| v.event_time.is_some_and(|t| (400..501).contains(&t)));
    chain.sort_by_key(|v| (v.event_time, v.id));
    ensure(chain.len() == 3, "missing temporal fixture")?;
    let cut = view.cut(view.head());
    let mut cursor = Value::Null;
    for (i, v) in chain.iter().enumerate() {
        let conn = if i == 0 { &mut *client } else { &mut *other };
        let page=conn.rpc(json!({"op":"range","cut":cut,"query":{"selector":"changes:event-time:400:501","prefix":"/branch/item"},
            "cursor":cursor,"limits":{"rows":1,"examined":1}}))?;
        ensure(
            page["cut"] == cut
                && page["selector"] == "changes:event-time:400:501"
                && page["kind"] == "any"
                && page["items"] == json!([view.version(v)])
                && page["examined"] == 1,
            "changed time order, identity or pin across client connections",
        )?;
        cursor = page
            .get("next")
            .cloned()
            .ok_or_else(|| super::invalid("missing remote range cursor"))?;
        ensure(
            if i + 1 == chain.len() {
                cursor.is_null()
            } else {
                cursor.as_str().is_some_and(|s| !s.is_empty())
            },
            "incorrect remote continuation",
        )?;
    }
    Ok(())
}

pub(super) fn search(client: &mut Peer, views: [&Local; 4]) -> Result<()> {
    for view in views {
        let cut = view.cut(view.head());
        let expected = model::answer(&view.plan, "qzbranch", Selection::Latest, view.head())?;
        let items: Vec<_> = expected
            .hits
            .iter()
            .map(|hit| {
                json!({"version":view.version(&hit.version),
            "score":{"numerator":hit.numerator,"denominator":hit.denominator}})
            })
            .collect();
        let actual = client
            .rpc(json!({"op":"search","text":"qzbranch","cut":cut,"options":{"rows":256}}))?;
        let path = if view.name == "main" { "index" } else { "scan" };
        ensure(
            actual["cut"] == cut
                && actual["branch"] == view.name
                && actual["terms"] == json!(expected.terms)
                && actual["selector"] == "latest"
                && actual["documents"] == expected.documents
                && actual["tokens"] == expected.tokens
                && actual["total_hits"] == items.len()
                && actual["path"] == path
                && actual["items"].as_array() == Some(&items)
                && actual.get("next") == Some(&Value::Null),
            "remote search changed ranking, coverage or matched version",
        )?;
    }
    Ok(())
}

pub(super) fn private_write(client: &mut Peer, other: &mut Peer, main: &Local) -> Result<()> {
    let base = main.cut(main.head());
    let branch = "remote-draft";
    let fork = client.rpc(json!({"op":"fork","name":branch,"base":base}))?;
    let id = crate::check_store::compare::parse_store_id(&fork["branch_id"])
        .map_err(qoredb_goals::GoalError::Invalid)?;
    ensure(
        fork["parent"] == base && id != main.store && fork["own_events"] == 0,
        "bad remote fork",
    )?;
    let mut cut =
        json!({"store_id":main.store,"branch":branch,"branch_id":id,"sequence":main.head()});
    let mutation = super::put("/service/private", "blue");
    let commit=client.rpc(json!({"op":"branch_transact","base":cut,"request":{"request_id":"private","mutations":[mutation]}}))?;
    let lookup = other.rpc(json!({"op":"branch_outcome","branch":branch,"id":"private"}))?;
    ensure(
        commit == lookup
            && commit["status"] == "committed"
            && commit["branch_id"] == json!(id)
            && commit["sequence"] == main.head() + 1,
        "branch decision did not survive another connection",
    )?;
    cut["sequence"] = json!(main.head() + 1);
    let point = |pin: &Value| json!({"op":"point","cut":pin,"entity":"/service/private","selector":"latest"});
    let visible = other.rpc(point(&cut))?;
    ensure(
        visible["origin_id"] == json!(id)
            && visible["operation"] == mutation["operation"]
            && other.rpc(point(&base))?.is_null()
            && other.rpc(json!({"op":"pin","branch":"main"}))? == base,
        "private write changed the parent",
    )
}
