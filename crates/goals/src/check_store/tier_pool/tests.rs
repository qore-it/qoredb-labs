use super::*;
use serde_json::json;

#[test]
fn failed_attempts_and_reused_staging_have_separate_charges() {
    let body = json!({
        "store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],
        "head":6,"external_through":6,"external_ranges":2,"external_bytes":2000,
        "enabled":true,"available_mask":255,"replicas":3,
        "read_attempts":3,"verified_reads":1,"missing":1,"corrupt":1,
        "failovers":1,"read_bytes":2000,"rejected_bytes":1000,
        "created":4,"reused":2,"written_bytes":4000,"readback_bytes":6000
    });
    Status::parse(body.clone()).unwrap();
    for (name, n) in [
        ("replicas", 2),
        ("available_mask", 85),
        ("read_attempts", 4),
        ("corrupt", u64::MAX),
        ("failovers", 0),
        ("failovers", 2),
        ("verified_reads", u64::MAX),
        ("rejected_bytes", 2000),
        ("readback_bytes", 3999),
        ("readback_bytes", 4000),
        ("created", u64::MAX),
        ("written_bytes", 0),
    ] {
        let mut forged = body.clone();
        forged[name] = json!(n);
        assert!(Status::parse(forged).is_err(), "{name}={n}");
    }
}

#[test]
fn selective_repair_rejects_wrong_slot_work_and_charges_verified_stage_adoption() {
    let mut members = [Member::default(); 8];
    members[0] = Member {
        checked: 1,
        read_bytes: 1200,
        ..Default::default()
    };
    members[4] = Member {
        checked: 1,
        missing: 1,
        created: 1,
        readback_bytes: 1200,
        ..Default::default()
    };
    let body = json!({
        "store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],
        "head":8,"external_through":6,"external_ranges":2,"external_bytes":2400,
        "after":0,"through":3,"next":3,"member":4,"scanned_ranges":1,
        "selected_ranges":1,"selected_bytes":1200,"source_read_bytes":0,"members":members,
    });
    Repair::parse(body.clone()).unwrap();
    for (name, value) in [
        ("member", json!(1)),
        ("member", json!(null)),
        ("through", json!(0)),
        ("scanned_ranges", json!(0)),
        ("source_read_bytes", json!(1200)),
        ("selected_bytes", json!(1199)),
        ("external_bytes", json!(1)),
        ("next", json!(null)),
    ] {
        let mut forged = body.clone();
        forged[name] = value;
        assert!(Repair::parse(forged).is_err(), "{name}");
    }
    let mut forged = body;
    forged["members"][4]["checked"] = json!(u64::MAX);
    assert!(Repair::parse(forged).is_err());
}

#[test]
fn balanced_pages_require_and_carry_the_donor_loads() {
    let mut members = [Member::default(); 8];
    members[0] = Member {
        checked: 1,
        read_bytes: 1_200,
        ..Default::default()
    };
    members[4] = Member {
        checked: 1,
        missing: 1,
        created: 1,
        readback_bytes: 1_200,
        ..Default::default()
    };
    let mut body = json!({
        "store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],
        "head":8,"external_through":6,"external_ranges":2,"external_bytes":2400,
        "after":0,"through":3,"next":3,"member":4,"scanned_ranges":1,
        "selected_ranges":1,"selected_bytes":1200,"source_read_bytes":0,"members":members,
    });
    Repair::parse(body.clone()).unwrap();
    assert!(Repair::parse_balanced(body.clone()).is_err());
    body["donor_load"] = json!([0, 0, 0, 0, 0, 0, 0, 900]);
    assert!(Repair::parse(body.clone()).is_err());
    let page = Repair::parse_balanced(body).unwrap();
    assert_eq!(page.donor_load, Some([0, 0, 0, 0, 0, 0, 0, 900]));
}

#[test]
fn paired_loss_and_recovery_totals_are_required_not_lower_bounds() {
    for key in [
        "admission_refusals",
        "loss_cases",
        "loss_failovers",
        "loss_missing",
        "loss_answers",
        "recover_source_bytes",
        "recover_read_bytes",
        "recover_rechecks",
        "recover_created",
        "recover_repaired",
        "recover_member_written_bytes",
        "recover_refusals",
        "recover_pages",
    ] {
        let mut forged = serde_json::to_value(fixture()).unwrap();
        forged[key] = json!(u64::MAX);
        assert!(
            validate(true, Some(serde_json::from_value(forged).unwrap())).is_err(),
            "{key}"
        );
    }
    let mut f = fixture();
    f.loss_survivor_masks.swap(0, 1);
    assert!(validate(true, Some(f)).is_err());
}
