//! Adversarial re-sealed omissions, positions, edges, diversions and priorities.
use super::format::{FileKind, High, MembershipPage, RouteFile, Rule, Suffix, sha256};
use super::gate::{Gate, Meter, Writer};
use super::route::{Interrupt, build_batch, publish_proposal};
use super::store::{Phase, Store};
use super::support::{capsule, name_for, suffix_value};
use super::tamper::{
    candidate_rules, file_mut, no_write, old_page, page_id_of, repair_page_route,
    repair_route_rule_pin, reseal, rewrite_rule_file,
};
use super::twine;
use serde_json::{Value, json};

pub fn probes(
    store: &Store,
    gate: &Gate,
    current: &mut Writer,
    high: High,
    scope: u8,
    tag: u64,
    m: &mut Meter,
) -> Value {
    let t1 = capsule(scope, name_for(scope, 0x4444, &suffix_value(50001)), tag);
    let t2 = capsule(
        scope,
        name_for(scope, 0x4444, &suffix_value(50002)),
        tag + 1,
    );
    let batch = [t1, t2];
    let base_prop = build_batch(store, gate, &batch, m).unwrap();
    let mut inputs = Vec::new();
    let before = m.clone();
    let mut wrong_input = t1;
    wrong_input.intent[0] ^= 1;
    inputs.push((
        "wrong-input",
        publish_proposal(
            store,
            gate,
            current,
            &base_prop,
            &[wrong_input, t2],
            Interrupt::None,
            m,
        )
        .unwrap_err(),
    ));
    assert!(no_write(&m.diff(&before)));
    let mut wrong_source = base_prop.clone();
    let mut moved = candidate_rules(&wrong_source).rules;
    let choices = [moved[0].source, moved[0].dest];
    let target = moved.last_mut().unwrap();
    target.source = choices.into_iter().find(|&i| i != target.source).unwrap();
    rewrite_rule_file(&mut wrong_source, &moved);
    repair_route_rule_pin(&mut wrong_source);
    reseal(&mut wrong_source);
    let wrong_source_err = publish_proposal(
        store,
        gate,
        current,
        &wrong_source,
        &batch,
        Interrupt::None,
        m,
    )
    .unwrap_err();
    assert_eq!(wrong_source_err, "wrong-source");
    assert!(no_write(&m.diff(&before)));
    let mut omission = base_prop.clone();
    let mut page = MembershipPage::decode(
        file_mut(&mut omission, FileKind::Page)
            .raw
            .as_slice()
            .try_into()
            .unwrap(),
    )
    .unwrap();
    let page_id = page_id_of(&base_prop, FileKind::Page);
    page.slots.pop();
    let raw = page.encode().unwrap().to_vec();
    {
        let pf = file_mut(&mut omission, FileKind::Page);
        pf.raw = raw;
        pf.pin.digest = sha256(&pf.raw);
    }
    repair_page_route(&mut omission, page_id);
    reseal(&mut omission);
    let before = m.clone();
    inputs.push((
        "omission",
        publish_proposal(store, gate, current, &omission, &batch, Interrupt::None, m).unwrap_err(),
    ));
    assert!(no_write(&m.diff(&before)));
    let mut wrong_pos = base_prop.clone();
    let mut page = MembershipPage::decode(
        file_mut(&mut wrong_pos, FileKind::Page)
            .raw
            .as_slice()
            .try_into()
            .unwrap(),
    )
    .unwrap();
    page.slots[0].position += 1;
    let raw = page.encode().unwrap().to_vec();
    {
        let pf = file_mut(&mut wrong_pos, FileKind::Page);
        pf.raw = raw;
        pf.pin.digest = sha256(&pf.raw);
    }
    repair_page_route(&mut wrong_pos, page_id_of(&base_prop, FileKind::Page));
    reseal(&mut wrong_pos);
    let before = m.clone();
    inputs.push((
        "wrong-position",
        publish_proposal(store, gate, current, &wrong_pos, &batch, Interrupt::None, m).unwrap_err(),
    ));
    assert!(no_write(&m.diff(&before)));
    let mut bad_edge_err = String::new();
    for step in 1..20u16 {
        let mut bad_edge = base_prop.clone();
        let rules = candidate_rules(&bad_edge);
        let mut rules = rules.rules;
        let last = rules.last_mut().unwrap();
        let (a, value) = last.coordinate();
        *last = Rule::from_coordinate(last.source, last.dest, a, (value + step) % 337).unwrap();
        rewrite_rule_file(&mut bad_edge, &rules);
        repair_route_rule_pin(&mut bad_edge);
        reseal(&mut bad_edge);
        let before = m.clone();
        let err = publish_proposal(store, gate, current, &bad_edge, &batch, Interrupt::None, m)
            .unwrap_err();
        assert!(no_write(&m.diff(&before)));
        if err == "wrong-rules" {
            bad_edge_err = err.to_string();
            break;
        }
        bad_edge_err = err.to_string();
    }
    assert_eq!(bad_edge_err, "wrong-rules");
    let mut diverted = base_prop.clone();
    let mut rules = candidate_rules(&diverted).rules;
    let last = *rules.last().unwrap();
    let (page_ref, kind) = old_page(store, high, last.source, m);
    let source_page = store
        .read_page(high, &page_ref, kind, Phase::Validation, m)
        .unwrap();
    let victim: Suffix = source_page.slots[0].suffix;
    let value0 = twine::eval(&victim, 0);
    *rules.last_mut().unwrap() = Rule::from_coordinate(last.source, last.dest, 0, value0).unwrap();
    rewrite_rule_file(&mut diverted, &rules);
    repair_route_rule_pin(&mut diverted);
    reseal(&mut diverted);
    let before = m.clone();
    inputs.push((
        "diverted-old-member",
        publish_proposal(store, gate, current, &diverted, &batch, Interrupt::None, m).unwrap_err(),
    ));
    assert!(no_write(&m.diff(&before)));
    let mut priority = base_prop.clone();
    let mut rules = candidate_rules(&priority).rules;
    let last = rules.len() - 1;
    rules.swap(0, last);
    rewrite_rule_file(&mut priority, &rules);
    repair_route_rule_pin(&mut priority);
    reseal(&mut priority);
    let before = m.clone();
    inputs.push((
        "wrong-priority",
        publish_proposal(store, gate, current, &priority, &batch, Interrupt::None, m).unwrap_err(),
    ));
    assert!(no_write(&m.diff(&before)));
    let mut wrong_route = base_prop.clone();
    {
        let rf = file_mut(&mut wrong_route, FileKind::Route);
        let mut route = RouteFile::decode(&rf.raw).unwrap();
        route.base[0].cut[0] ^= 1;
        rf.raw = route.encode().unwrap();
    }
    reseal(&mut wrong_route);
    let before = m.clone();
    inputs.push((
        "wrong-old-route",
        publish_proposal(
            store,
            gate,
            current,
            &wrong_route,
            &batch,
            Interrupt::None,
            m,
        )
        .unwrap_err(),
    ));
    assert!(no_write(&m.diff(&before)));

    assert_eq!(
        inputs.iter().map(|item| item.1).collect::<Vec<_>>(),
        [
            "wrong-input",
            "wrong-page",
            "wrong-page",
            "diverted-member",
            "priority",
            "wrong-route"
        ]
    );
    json!({
        "wrong_input": inputs[0].1,
        "wrong_source":wrong_source_err,
        "omission": inputs[1].1,
        "wrong_position": inputs[2].1,
        "bad_edge": bad_edge_err,
        "diverted_old_member": inputs[3].1,
        "wrong_priority": inputs[4].1,
        "wrong_old_route": inputs[5].1,
        "writes_before_selection": 0,
    })
}
