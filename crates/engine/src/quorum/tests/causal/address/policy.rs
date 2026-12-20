use super::super::intersection::TraceNet;
use super::super::oracle::Oracle;
use super::super::support::*;
use super::super::*;
use super::{LAYOUT, fields_net};

#[test]
fn fields_revocation_and_erasure_retire_and_invalidate_old_readers() {
    for rule in [Rule::Deny(10, true), Rule::Erase(10)] {
        let erase = matches!(rule, Rule::Erase(_));
        let d = Domain::new();
        let base = fields_net(&d, 3, 7, 7);
        let (traced, trace) = TraceNet::new(base.clone());
        let mut l = Leader::elect_layout(d.cfg, 1, traced, LAYOUT).unwrap();
        trace.start();
        let first = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
        let batch = publish_checked(&mut l, &first, 1);
        trace.stop();
        let mut oracle = Oracle::new();
        oracle.apply_outcomes(0, &first, &batch.outcomes);
        flush(&base);
        let image = trace.image(d.cfg, 1, 0);
        let v8 = view_of(&l);
        assert_eq!(
            point(&l, 0, v8.clone(), 10, Select::Latest).unwrap(),
            oracle.expected_point(10, Select::Latest)
        );
        assert_eq!(
            base.peers[0]
                .lock()
                .unwrap()
                .audit_online_index(&image)
                .unwrap()
                .len(),
            1
        );
        let mut before = l.begin(0, 0, 101).unwrap();
        assert!(
            l.point(&mut before, 10, Select::Latest)
                .unwrap()
                .document
                .is_some()
        );

        let receipt = l
            .commit(&policy_command(view_of(&l), 900, rule.clone()))
            .unwrap();
        assert_eq!(receipt.sequence, 9);
        oracle.apply_policy(&rule);
        let o9 = oracle.clone();
        flush(&base);
        for member in 0..2 {
            let node = base.peers[member].lock().unwrap();
            assert!(matches!(
                node.audit_online_index(&image),
                Err(Failure::Unavailable)
            ));
            assert!(matches!(node.audit_fields(), Err(Failure::Unavailable)));
        }
        assert!(l.point(&mut before, 10, Select::Latest).is_err());
        let v9 = view_of(&l);
        assert_eq!(v9.policy, 9);
        let h8 = at_cut(&l, 0, 0, 8);
        assert_eq!(h8.policy, 9);
        for view in [v9, h8] {
            let doc = point(&l, 0, view.clone(), 10, Select::Latest)
                .unwrap()
                .unwrap();
            assert_eq!(doc.edit, if erase { Edit::Erased } else { Edit::Denied });
            assert_eq!(Some(doc), o9.expected_point(10, Select::Latest));
            assert_eq!(
                point(&l, 0, view.clone(), 11, Select::Latest).unwrap(),
                o9.expected_point(11, Select::Latest)
            );
        }
        let mut fresh = l.begin(0, 0, 901).unwrap();
        let denied = if erase {
            branches::Error::Erased
        } else {
            branches::Error::Forbidden
        };
        assert!(matches!(
            l.point(&mut fresh, 10, Select::Latest),
            Err(Failure::Rejected(e)) if e == denied
        ));
    }
}
