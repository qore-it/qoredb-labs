use super::super::build_shapes;
use super::super::engine::{Authority, Doc, DocId, Index, Meter, Outcome, TermMode, oracle, query};
use super::fixture;

#[test]
fn denial_unavailability_and_withheld_representatives_never_infer_empty() {
    let (inputs, docs) = fixture::fixture();
    let shapes = build_shapes(&inputs, &docs).expect("shapes");
    let shape = shapes.first().expect("shape");
    let visible = shape.max_position;
    let base = Index::build(&shape.docs, visible);
    let term = base.literal.keys().next().cloned().expect("term");
    let rep = base
        .bucket(&term)
        .iter()
        .find_map(|entry| {
            let doc = shape.docs.iter().find(|doc| doc.id == entry.rep.id)?;
            let word = doc.text.get(entry.rep.start..entry.rep.end)?;
            word.eq_ignore_ascii_case(&term).then_some(entry.rep)
        })
        .expect("representative");
    let authorized_bytes: u64 = shape
        .docs
        .iter()
        .filter(|doc| doc.id.position <= visible && doc.id != rep.id)
        .map(|doc| u64::try_from(doc.text.len()).expect("bounded"))
        .sum();

    let mut withheld = Authority::all();
    withheld.withheld.insert(rep.id);
    let withheld_expected = oracle(
        &shape.docs,
        visible,
        std::slice::from_ref(&term),
        Some(&withheld),
    );
    let mut meter = Meter::default();
    let outcome = query(
        &shape.docs,
        visible,
        Some(&base),
        TermMode::Borrow,
        std::slice::from_ref(&term),
        Some(&withheld),
        &mut meter,
    );
    assert!(outcome.same_answer(&withheld_expected));
    assert!(meter.withheld_refusals > 0);
    assert!(meter.withheld_bytes_not_read >= rep.len());
    assert_eq!(meter.scan_bytes, authorized_bytes + 472);
    assert_eq!(meter.coverage_rebuild_bytes, 0);

    let mut denied = Authority::all();
    denied.denied_keys.insert(rep.id.key);
    let denied_expected = oracle(
        &shape.docs,
        visible,
        std::slice::from_ref(&term),
        Some(&denied),
    );
    let mut meter = Meter::default();
    let outcome = query(
        &shape.docs,
        visible,
        Some(&base),
        TermMode::Borrow,
        std::slice::from_ref(&term),
        Some(&denied),
        &mut meter,
    );
    assert!(outcome.same_answer(&denied_expected));
    assert!(meter.denied_refusals > 0);
    assert_eq!(meter.coverage_rebuild_bytes, 0);
    assert_eq!(meter.denied_bytes_not_read, rep.len());
    assert_eq!(meter.scan_bytes, authorized_bytes);

    let mut no_scan = withheld.clone();
    no_scan.scan = false;
    let mut meter = Meter::default();
    let denied_fallback = query(
        &shape.docs,
        visible,
        Some(&base),
        TermMode::Borrow,
        std::slice::from_ref(&term),
        Some(&no_scan),
        &mut meter,
    );
    assert!(matches!(denied_fallback, Outcome::Denied(_)));
    assert_eq!(meter.scan_bytes, 0);
    assert!(meter.denied_outcomes > 0);

    let absent = vec!["absentterm0".to_string()];
    let absent_expected = oracle(&shape.docs, visible, &absent, Some(&Authority::all()));
    assert!(matches!(absent_expected, Outcome::Answered { .. }));
    assert!(absent_expected.hits().expect("answered").is_empty());
    let mut meter = Meter::default();
    let missing_authority = query(
        &shape.docs,
        visible,
        Some(&base),
        TermMode::Literal,
        &absent,
        None,
        &mut meter,
    );
    assert_eq!(missing_authority, Outcome::Unavailable("missing authority"));
    assert!(meter.missing_authority > 0);
    assert!(meter.unavailable_outcomes > 0);

    let mut unavailable = base.clone();
    unavailable.dictionary_available = false;
    let mut meter = Meter::default();
    let fallback = query(
        &shape.docs,
        visible,
        Some(&unavailable),
        TermMode::Literal,
        std::slice::from_ref(&term),
        Some(&Authority::all()),
        &mut meter,
    );
    let expected = oracle(
        &shape.docs,
        visible,
        std::slice::from_ref(&term),
        Some(&Authority::all()),
    );
    assert!(fallback.same_answer(&expected));
    assert!(meter.unavailable_dictionary > 0);
    let mut no_scan = Authority::all();
    no_scan.scan = false;
    let mut meter = Meter::default();
    let unavailable_fallback = query(
        &shape.docs,
        visible,
        Some(&unavailable),
        TermMode::Literal,
        &absent,
        Some(&no_scan),
        &mut meter,
    );
    assert_eq!(
        unavailable_fallback,
        Outcome::Unavailable("coverage unavailable and scan not authorized")
    );
    assert_eq!(meter.scan_bytes, 0);
    let missing_dictionary = query(
        &shape.docs,
        visible,
        Some(&unavailable),
        TermMode::Literal,
        &absent,
        None,
        &mut Meter::default(),
    );
    assert_eq!(
        missing_dictionary,
        Outcome::Unavailable("missing authority")
    );

    let id = DocId {
        position: 1,
        ordinal: 0,
        key: 0,
    };
    let single = vec![Doc {
        id,
        text: "unique".into(),
        tokens: 1,
    }];
    let single_index = Index::build(&single, 1);
    let term = vec!["unique".to_string()];
    let mut withheld = Authority::all();
    withheld.withheld.insert(id);
    let expected = oracle(&single, 1, &term, Some(&withheld));
    assert_eq!(expected.hits().expect("answered").len(), 1);
    let mut meter = Meter::default();
    let outcome = query(
        &single,
        1,
        Some(&single_index),
        TermMode::Borrow,
        &term,
        Some(&withheld),
        &mut meter,
    );
    assert!(outcome.same_answer(&expected));
    assert!(meter.withheld_refusals > 0);
    assert!(meter.fallback_answers > 0);
    let unknown = query(
        &single,
        1,
        Some(&single_index),
        TermMode::Borrow,
        &term,
        None,
        &mut Meter::default(),
    );
    assert_eq!(unknown, Outcome::Unavailable("missing authority"));
}
