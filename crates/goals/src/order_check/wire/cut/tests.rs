use super::*;
use crate::order_check::tests::sample;

fn fixture(arm: Arm) -> (History, Sample) {
    let case = Case {
        arm,
        repeat: 0,
        bytes: 472,
        race: true,
        wide: true,
    };
    let h = history::build([8; 16], case, Study::Cut).unwrap();
    let mut s = sample(case, &h);
    for v in &mut s.voters {
        v.frame_growth = Some([if arm.reference() { 400 } else { 0 }, 300, 200]);
        if arm.reference() {
            v.ledger_ack += 1;
            v.ledger_end += 1;
            v.writes = 8;
            v.written_bytes = h.target.input_bytes;
            if !arm.sealed() {
                v.reads = 8;
                v.read_bytes = h.target.input_bytes;
            }
        }
    }
    (h, s)
}

#[test]
fn chain_commits_the_input_address_and_verdict_but_not_the_physical_layout() {
    let (baseline, control) = fixture(Arm::Delta);
    let (linked, inline) = fixture(Arm::Inline);
    assert_ne!(inline.head, control.head);
    assert_eq!(baseline.target.claims, linked.target.claims);
    for arm in [
        Arm::Inline,
        Arm::InlineSeal,
        Arm::Reference,
        Arm::ReferenceSeal,
    ] {
        let (h, mut s) = fixture(arm);
        assert_eq!(s.head, inline.head);
        assert_eq!(s.cuts, control.cuts);
        assert_eq!(s.outcomes, control.outcomes);
        assert_eq!(h.target.heads, linked.target.heads);
        validate(&s, s.case, &h).unwrap();
        s.voters[1].frame_growth = Some([u64::MAX, 1, 1]);
        assert!(validate(&s, s.case, &h).is_err());
        s.voters[1].frame_growth = None;
        assert!(validate(&s, s.case, &h).is_err());
    }
}

fn op(member: usize, resolved: u64, bound: u64, frames: u64, bytes: u64) -> Pair {
    Pair{
        start:1,end:2,bytes:0,member,vote:None,call:Value::Null,reply:Value::Null,probing:None,
        cut:(member<2).then(||json!({"resolved":resolved,"bound_bytes":bound,"checked_frames":frames,"checked_bytes":bytes})),
    }
}

#[test]
fn the_frame_guard_checks_the_deposit_and_the_vote_on_each_survivor() {
    let (_, s) = fixture(Arm::ReferenceSeal);
    let offered = [
        op(0, 0, 400, 1, 400),
        op(1, 0, 400, 1, 400),
        op(2, 0, 0, 0, 0),
    ];
    let mut order = [
        op(0, 0, 200, 1, 400),
        op(1, 0, 200, 1, 400),
        op(0, 0, 0, 2, 600),
        op(1, 0, 0, 2, 600),
    ];
    verify_frames(&offered, &[], &order, &s).unwrap();
    for wrong in [
        op(1, 0, 0, 1, 200),
        op(1, 0, 0, 2, 599),
        op(1, 8, 0, 2, 600),
        op(1, 0, 200, 2, 600),
    ] {
        order[3] = wrong;
        assert!(verify_frames(&offered, &[], &order, &s).is_err());
    }
    order[3] = op(1, 0, 0, 2, 600);
    order[0] = op(0, 0, 200, 0, 0);
    assert!(verify_frames(&offered, &[], &order, &s).is_err());
    let (_, control) = fixture(Arm::Reference);
    assert!(verify_frames(&offered, &[], &order, &control).is_err());
}

#[test]
fn offer_binds_mode_parent_and_the_unanswered_payload() {
    let (h, s) = fixture(Arm::InlineSeal);
    let domain = [8u8; 16];
    let cfg = json!({"domain":domain,"generation":1,"design":"Complete","placement":[10,20,30]});
    let mut ops:Vec<_>=(0..3).map(|m|{
        let mut p=op(m,0,0,0,0);
        p.call=json!({"Offer":[h.initial,s.case.arm,h.target.inputs]});
        if m<2 {
            let owners=[[m as u8;16],[m as u8+2;16]];
            let state=json!({"member":m,"head":h.initial,"config":cfg,"accepted":null,"term":2,"volumes":owners});
            p.reply=json!({"Offered":[state,h.offer,h.target.plan["work"]]});
            p.probing=Some(json!({"probes":32,"check":null}));
        }
        p
    }).collect();
    let audit = |p: &[Pair]| offer(p, &h, &s, &cfg, &mut [None, None]);
    audit(&ops).unwrap();
    ops[0].reply["Offered"][1] = json!(fixture(Arm::ReferenceSeal).0.offer);
    assert!(audit(&ops).is_err());
    ops[0].reply["Offered"][1] = json!(h.offer);
    ops[2].call["Offer"][2][0]["id"] = json!(999);
    assert!(audit(&ops).is_err());
    ops[2].call = ops[0].call.clone();
    ops[1].reply["Offered"][0]["head"] = h.target.tip.clone();
    assert!(audit(&ops).is_err());
}
