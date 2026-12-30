use qoredb::{SearchHit, SearchScore, SearchSelector, Selector, Store, Transaction};
use serde::Serialize;
use std::collections::BTreeSet;

use super::format::*;
use super::model::Model;
use super::oracle;
use super::query::QueryOptions;

#[derive(Clone, Debug, Serialize)]
pub struct PolicyStats {
    pub ok: bool,
    pub all_ok: bool,
    pub denied_absent: bool,
    pub score_changed: bool,
    pub open_before: SearchScore,
    pub denied_after: SearchScore,
    pub cursor_refused: bool,
    pub tail_no_continuation: bool,
    pub tail_members_parsed: u64,
    pub lower_band_tail_no_continuation: bool,
    pub lower_band_tail_members_parsed: u64,
}

pub fn verify_policy(model: &Model, full: &Store, transactions: &[Transaction]) -> PolicyStats {
    let latest = SearchSelector::One(Selector::Latest);
    let cut = full.pin(Some(65)).unwrap();
    let open = Policy::open();
    let deny = Policy::deny("deny-one", "bulk/010");
    let open_options = QueryOptions {
        selector: latest,
        rows: 256,
        examined: 100_000,
        after: None,
        policy: open.clone(),
    };
    let deny_options = QueryOptions {
        policy: deny.clone(),
        ..open_options.clone()
    };
    let open_page = model.query(cut, "red", &open_options).unwrap();
    let denied_page = model.query(cut, "red", &deny_options).unwrap();
    let denied_oracle = oracle::rerank(transactions, 65, "red", latest, &deny).unwrap();
    let open_oracle = oracle::rerank(transactions, 65, "red", latest, &open).unwrap();
    assert_eq!(denied_page.items, denied_oracle.items);
    assert_eq!(denied_page.documents, denied_oracle.documents);
    assert_eq!(denied_page.tokens, denied_oracle.tokens);
    assert!(
        denied_page
            .items
            .iter()
            .all(|h| h.version.entity != "bulk/010")
    );
    assert!(
        open_page
            .items
            .iter()
            .any(|h| h.version.entity == "bulk/010")
    );
    let score_of = |hits: &[SearchHit], entity: &str| {
        hits.iter()
            .find(|h| h.version.entity == entity)
            .map(|h| h.score)
            .unwrap()
    };
    let before = score_of(&open_page.items, "tie/a");
    let after = score_of(&denied_page.items, "tie/a");
    assert_ne!(before, after);
    let open_again = model.query(cut, "red", &open_options).unwrap();
    assert_eq!(open_again.items, open_oracle.items);
    let all_selector = SearchSelector::All;
    let all_deny = Policy::deny("deny-restore", "restore/red");
    let all_page = model
        .query(
            cut,
            "red",
            &QueryOptions {
                selector: all_selector,
                rows: 256,
                examined: 100_000,
                after: None,
                policy: all_deny.clone(),
            },
        )
        .unwrap();
    let all_oracle = oracle::rerank(transactions, 65, "red", all_selector, &all_deny).unwrap();
    assert_eq!(all_page.items, all_oracle.items);
    assert_eq!(all_page.documents, all_oracle.documents);
    assert!(
        all_page
            .items
            .iter()
            .all(|h| h.version.entity != "restore/red")
    );
    let page1 = model
        .query(
            cut,
            "red",
            &QueryOptions {
                selector: latest,
                rows: 2,
                examined: 100_000,
                after: None,
                policy: open.clone(),
            },
        )
        .unwrap();
    let token = page1.next.expect("next");
    let bad = model.query(
        cut,
        "red",
        &QueryOptions {
            selector: latest,
            rows: 2,
            examined: 100_000,
            after: Some(token),
            policy: deny,
        },
    );
    assert!(matches!(bad, Err(Refusal::InvalidCursor)));

    let tail_policy = Policy::deny("deny-tail", "select/zephyr");
    let tail = model
        .query(
            cut,
            "zephyr",
            &QueryOptions {
                selector: latest,
                rows: 1,
                examined: 100_000,
                after: None,
                policy: tail_policy.clone(),
            },
        )
        .unwrap();
    let tail_oracle = oracle::rerank(transactions, 65, "zephyr", latest, &tail_policy).unwrap();
    assert_eq!(tail.items, tail_oracle.items);
    assert_eq!(tail.items.len(), 1);
    assert!(tail.next.is_none());
    assert_eq!(tail.work.members_parsed, 2);

    let mut denied = BTreeSet::new();
    denied.insert("restore/red".to_owned());
    denied.insert("conj/both".to_owned());
    let band_policy = Policy {
        label: "deny-lower-bands".into(),
        denied,
    };
    let band = model
        .query(
            cut,
            "red",
            &QueryOptions {
                selector: latest,
                rows: 39,
                examined: 100_000,
                after: None,
                policy: band_policy.clone(),
            },
        )
        .unwrap();
    let band_oracle = oracle::rerank(transactions, 65, "red", latest, &band_policy).unwrap();
    assert_eq!(band.items, band_oracle.items);
    assert_eq!(band.items.len(), 39);
    assert!(band.next.is_none());
    assert_eq!(band.work.members_parsed, 41);

    PolicyStats {
        ok: true,
        all_ok: true,
        denied_absent: true,
        score_changed: true,
        open_before: before,
        denied_after: after,
        cursor_refused: true,
        tail_no_continuation: tail.next.is_none(),
        tail_members_parsed: tail.work.members_parsed,
        lower_band_tail_no_continuation: band.next.is_none(),
        lower_band_tail_members_parsed: band.work.members_parsed,
    }
}
