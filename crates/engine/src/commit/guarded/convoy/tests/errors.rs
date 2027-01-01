use crate::Error;

use super::super::Resolvers;
use super::support::{commit_request, create, damage_index, put, range, request};

#[test]
fn missing_coverage_refuses_without_publication() {
    for parallel in [false, true] {
        for lose_history in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("db");
            let mut db = create(&root);
            db.commit(&commit_request("seed", vec![put("covered", "value")]))
                .unwrap();
            damage_index(&db, lose_history, "covered", 1);
            let base = db.pin(None).unwrap();
            let pool = Resolvers::new(parallel).unwrap();
            let input = request(
                "coverage/missing",
                vec![range("covered", "coveredz")],
                vec![],
            );
            let result = pool.transact(&mut db, vec![(base, input)]);
            assert!(
                matches!(result, Err(Error::Corrupt(_))),
                "parallel={parallel} lose_history={lose_history}"
            );
            assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        }
    }
}
