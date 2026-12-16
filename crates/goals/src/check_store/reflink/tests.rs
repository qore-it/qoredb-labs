use super::*;
use crate::check_store::{
    extent::{self, Sheet, charge::Charge},
    placement::RANGES,
    scrub::{Status, Work},
    tier_code::Repair,
};
use serde_json::{Value, json};

fn work(charge: Charge) -> Work {
    Work {
        scanned_ranges: charge.scanned_ranges,
        shard_bytes: charge.shard_bytes,
        record_bytes: charge.record_bytes,
        route_bytes: charge.route_bytes,
        pair_checks: charge.pair_checks,
        pair_rejections: charge.pair_rejections,
        members: charge.members,
        work_us: 40,
        max_work_us: 10,
    }
}

pub(crate) fn fixture(capability: Capability) -> Observation {
    let e = extent::fixture();
    let store_id = e.layout.store_id;
    let sheet = Sheet::derive(&e.objects, WIDTH).unwrap();
    let page = |kind, n| offline(store_id, &e.objects, &sheet, capability, kind, n).unwrap();
    let zero = Reflink::default();
    let (one, single) = oracle::damaged_sweep(&e.objects, &sheet, capability, 1, false).unwrap();
    let (back, returned) = oracle::damaged_sweep(&e.objects, &sheet, capability, 1, true).unwrap();
    Observation {
        store_id,
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        external_bytes: e.external_bytes,
        width: WIDTH,
        counts: sheet.counts.clone(),
        files: sheet.files(),
        coded_bytes: sheet.coded_bytes(),
        capability,
        single: page(Kind::Eligible, 1),
        multiple: page(Kind::Eligible, 2),
        wrong_length: page(Kind::WrongLength, 0),
        all_damaged: page(Kind::AllDamaged, 0),
        missing: page(Kind::Missing, 0),
        withheld: page(Kind::Unexamined, 1),
        objects: e.objects,
        live: Reading {
            status: Status {
                work: work(one),
                ..e.repaired
            },
            work: single,
            return_work: zero,
        },
        held: Reading {
            status: e.held,
            work: zero,
            return_work: zero,
        },
        returned: Reading {
            status: Status {
                return_work: work(back),
                ..e.complete
            },
            work: zero,
            return_work: returned,
        },
        pages: 6,
        answers: ANSWERS,
        statuses: STATUSES,
        launch_refusals: LAUNCH_REFUSALS,
        page_refusals: PAGE_REFUSALS,
        malformed: MALFORMED,
    }
}

#[test]
fn earlier_healthy_helpers_pair_before_a_second_rejection() {
    let id = [
        77, 40, 65, 59, 90, 148, 141, 135, 107, 107, 137, 42, 84, 57, 13, 215,
    ];
    let objects = crate::check_store::placement::seed::objects(id).unwrap();
    let sheet = Sheet::derive(&objects, WIDTH).unwrap();
    let all = offline(id, &objects, &sheet, Capability::Clone, Kind::AllDamaged, 0).unwrap();
    assert_eq!(
        (all.extent, all.slot, all.pieces, all.file_bytes),
        (1, 5, 5, 1762)
    );
    assert_eq!((all.page.pair_checks, all.page.pair_rejections), (22, 6));
    assert_eq!(all.page.members[5].read_bytes, 4562);
}

#[test]
fn both_outcomes_bill_the_whole_readback_but_only_clones_patch() {
    for capability in [Capability::Clone, Capability::Fallback] {
        let o = fixture(capability);
        validate(&o).unwrap();
        let slot = usize::from(o.single.slot);
        let bytes = o.single.file_bytes;
        assert_eq!(o.single.page.members[slot].readback_bytes, bytes);
        assert_eq!(o.multiple.page.members[slot].readback_bytes, bytes);
        assert_eq!(o.multiple.page.members[slot].damaged, 2);
        assert_eq!(o.missing.page.members[slot].missing, o.single.pieces);
        assert_eq!(o.wrong_length.page.members[slot].damaged, o.single.pieces);
        assert_eq!(
            o.withheld.page.members[usize::from(o.withheld.slot)].checked,
            0
        );
        assert_eq!(o.returned.status.work, o.held.status.work);
        let n = o.single.page.members[slot].written_bytes;
        if capability == Capability::Clone {
            assert!(n > 0 && n < o.multiple.page.members[slot].written_bytes);
            assert_eq!(o.returned.return_work.patched_pieces, 1);
            assert_eq!(o.returned.return_work.fallback_files, 0);
        } else {
            assert_eq!(n, bytes);
            assert_eq!(o.returned.return_work.fallback_files, 1);
            assert_eq!(o.returned.return_work.patched_bytes, 0);
        }
    }
}

#[test]
fn all_six_pages_and_the_three_sweep_states_reject_changed_fields() {
    let fixture = json!(fixture(Capability::Clone));
    for path in [
        "/store_id/0",
        "/objects/7/length",
        "/objects/1/digest/0",
        "/counts/2",
        "/files",
        "/head",
        "/width",
        "/coded_bytes",
        "/external_bytes",
        "/launch_refusals",
        "/malformed",
        "/answers",
        "/pages",
        "/statuses",
        "/single/reflink/patched_pieces",
        "/multiple/reflink/patched_bytes",
        "/single/reflink/fallback_bytes",
        "/single/damaged/0",
        "/multiple/damaged/1",
        "/single/extent",
        "/single/slot",
        "/single/pieces",
        "/single/file_bytes",
        "/single/page/members/0/read_bytes",
        "/multiple/page/pair_checks",
        "/missing/page/withhold",
        "/missing/page/members/1/written_bytes",
        "/all_damaged/page/pair_rejections",
        "/wrong_length/page/store_id/0",
        "/withheld/slot",
        "/withheld/page/members/2/checked",
        "/live/status/verified_through",
        "/live/status/work/work_us",
        "/live/status/work/members/0/written_bytes",
        "/live/status/passes",
        "/live/work/patched_bytes",
        "/held/status/verified_ranges",
        "/held/status/passes",
        "/held/status/work/members/3/created",
        "/held/work/cloned_files",
        "/returned/status/target_ranges",
        "/returned/status/work/record_bytes",
        "/returned/return_work/cloned_bytes",
        "/returned/status/return_work/pair_checks",
        "/returned/status/return_work/members/7/readback_bytes",
    ] {
        let mut value = fixture.clone();
        let n = value.pointer_mut(path).expect(path);
        *n = json!(n.as_u64().expect(path) + 1);
        let result = serde_json::from_value::<Observation>(value);
        assert!(
            result.is_err() || validate(&result.unwrap()).is_err(),
            "{path}"
        );
    }
}

#[test]
fn capability_and_extreme_claims_cannot_create_credit() {
    let original = fixture(Capability::Clone);
    let mut changed = original.clone();
    changed.capability = Capability::Fallback;
    assert!(validate(&changed).is_err());
    let mut value = json!(original);
    for path in [
        "/live/status/passes",
        "/multiple/reflink/patched_bytes",
        "/single/extent",
        "/objects/2/length",
        "/single/page/members/1/checked",
        "/returned/status/return_work/work_us",
    ] {
        let old = value.pointer(path).unwrap().clone();
        *value.pointer_mut(path).unwrap() = json!(u64::MAX);
        assert!(validate(&serde_json::from_value(value.clone()).unwrap()).is_err());
        *value.pointer_mut(path).unwrap() = old;
    }
    assert!(Reflink::cloned(u64::MAX, 1, u64::MAX).check().is_err());
    assert!(Reflink::cloned(30, 0, 0).check().is_err());
    assert!(Reflink::whole(u64::MAX).check().is_ok());
    for (object, key) in [
        ("/single/page", "next"),
        ("/live/status", "held_group"),
        ("/multiple/reflink", "fallback_bytes"),
        ("/returned", "return_work"),
    ] {
        let mut missing = value.clone();
        missing
            .pointer_mut(object)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key);
        assert!(
            serde_json::from_value::<Observation>(missing).is_err(),
            "{object}.{key}"
        );
    }
}

#[test]
fn legacy_and_opted_in_wire_shapes_cannot_substitute_for_each_other() {
    let o = fixture(Capability::Clone);
    let mut coded = json!(o.live.status);
    assert!(Reading::parse(coded.clone(), o.store_id).is_err());
    coded["work"]["reflink"] = json!(o.live.work);
    assert!(Reading::parse(coded.clone(), o.store_id).is_err());
    coded["return_work"]["reflink"] = json!(o.live.return_work);
    assert_eq!(Reading::parse(coded.clone(), o.store_id).unwrap(), o.live);
    assert!(Status::shape(coded.clone()).is_err());
    coded["work"]["reflink"]["extra"] = json!(1);
    assert!(Reading::parse(coded, o.store_id).is_err());
    let mut page = json!(o.multiple.page);
    assert!(Repair::parse_reflink(page.clone()).is_err());
    page["reflink"] = json!(o.multiple.reflink);
    assert_eq!(
        Repair::parse_reflink(page.clone()).unwrap().0,
        o.multiple.page
    );
    assert!(Repair::parse(page.clone()).is_err());
    page["reflink"] = Value::Null;
    assert!(Repair::parse_reflink(page).is_err());
}

#[test]
fn recorded_evidence_requires_all_checks() {
    let o = fixture(Capability::Clone);
    assert!(validate_recorded(|_| true, None).is_err());
    assert!(validate_recorded(|id| id == "reflink.audit", Some(&o)).is_err());
    assert!(validate_recorded(|_| false, Some(&o)).is_err());
    validate_recorded(|_| true, Some(&o)).unwrap();
    validate_recorded(|_| false, None).unwrap();
}
