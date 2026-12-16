//! Exact extent layout: names, concatenation, accounting and grouping.
use super::support::*;
use qoredb::CodePlacement;

const POSITIONS: usize = 24;

/// The extent binding must be the control's four half-shards per range, cut
/// into whole-width groups: the same bytes, the same masks, one file per
/// populated slot, named by the durable extent id.
#[test]
fn extent_files_hold_the_control_half_shards_in_order_without_a_header() {
    let dir = ramp(POSITIONS);
    let wide = copy(dir.path());
    let root = dir.path();
    let answers = reference(root);
    let sizes = sizes(root, POSITIONS);
    assert_eq!(sizes.ranges(), 6);
    let control = control(root, &sizes);
    assert_eq!(
        control.created,
        4 * sizes.ranges(),
        "the conventional control writes one file per piece"
    );
    assert_eq!(seal_backlog(root, POSITIONS), sizes.ranges());

    let width = 4;
    let mut server = bind(root, Plan::extents(width)).unwrap();
    let mut c = server.client();
    ready(&mut c, POSITIONS as u64);
    let state = wait_ranges(&mut c, sizes.ranges());
    let want = Expected::closed(&sizes, width);
    let chunks = control.chunks(width);
    let expected = control.expected(width);
    assert_status(&state, &want, expected.len());
    assert_eq!(state.store_id, store_id(&mut c));

    assert_eq!(state.extents, chunks.len() as u64);
    assert_eq!(
        sizes.ranges_at(width),
        chunks
            .iter()
            .map(|chunk| chunk.rows.len() as u64)
            .collect::<Vec<_>>(),
        "the last extent is the partial sealed tail, never a wait"
    );
    check_files(root, &expected);
    assert_eq!(state.files, expected.len() as u64);
    assert!(
        state.files < control.created,
        "grouping writes fewer physical files than one per piece"
    );

    // One reference per range and physical write/read-back totals.
    let code = c.tier_code().unwrap();
    assert_eq!(
        code.created,
        expected.len() as u64,
        "one file per populated slot"
    );
    assert_eq!(code.reused, 0);
    assert_eq!(
        code.written_bytes, state.coded_bytes,
        "written bytes are physical"
    );
    assert!(code.readback_bytes >= code.written_bytes);
    assert_eq!(
        code.written_bytes,
        2 * state.external_bytes + 2 * sizes.odd(),
        "four halves per range charge every padded byte once"
    );

    // One transfer per extent, never per range.
    let group = workers(&mut c);
    assert_eq!(group.transfers, chunks.len() as u64);
    assert_eq!(group.max_transfer_ranges, width as u64);
    let chunk_bytes = sizes.chunk_bytes(width);
    assert_eq!(
        group.max_transfer_bytes,
        *chunk_bytes.iter().max().unwrap(),
        "a transfer is charged its logical object bytes"
    );
    assert_eq!((group.scrub_batch, group.scrub_lanes), (0, 0));

    let cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, &answers);
    server.stop();

    // The same closed seed at a wider width groups all six ranges once; the
    // half-shards are the control's, cut into one group.
    assert_eq!(seal_backlog(wide.path(), POSITIONS), sizes.ranges());
    let mut wide_server = bind(wide.path(), Plan::extents(8)).unwrap();
    let mut c = wide_server.client();
    ready(&mut c, POSITIONS as u64);
    let wide_state = wait_ranges(&mut c, sizes.ranges());
    assert_eq!(wide_state.extents, 1);
    assert_eq!(wide_state.width, 8);
    assert_eq!(
        wide_state.coded_bytes, state.coded_bytes,
        "a wider extent stores the same half-shards"
    );
    check_files(wide.path(), &control.expected(8));
    wide_server.stop();
}

/// Width is validated before any transfer and refused once published.
#[test]
fn extent_width_is_bounded_and_fixed_after_the_first_installed_group() {
    let dir = sample(16);
    let root = dir.path();
    for width in [0usize, 1, 257, 4096] {
        assert!(
            open(root, Some(CodePlacement::Window), Some(width)).is_err(),
            "width {width} was accepted"
        );
        assert!(
            read_extents(root).is_empty(),
            "a refused width wrote a file"
        );
    }
    for width in [2usize, 256] {
        let store = open(root, Some(CodePlacement::Window), Some(width)).unwrap();
        let state = store_extents(&store);
        assert_eq!(
            (state.extents, state.files, state.reference_bytes),
            (0, 0, 0)
        );
        assert!(!state.durable, "an unused request committed a marker");
        drop(store);
    }

    assert_eq!(seal_backlog(root, 16), 4);
    let mut server = bind(root, Plan::extents(2)).unwrap();
    let mut c = server.client();
    ready(&mut c, 16);
    let state = wait_ranges(&mut c, 4);
    assert_eq!((state.width, state.extents), (2, 2));
    let files = read_extents(root);
    assert!(!files.is_empty(), "nothing was installed");
    server.stop();

    // Omitted width inherits the published choice and reuses every file.
    let inherited = open(root, None, None).unwrap();
    let state = store_extents(&inherited);
    assert_eq!((state.width, state.extents, state.durable), (2, 2, true));
    assert_eq!(read_extents(root), files, "reopening rewrote an extent");
    drop(inherited);

    // A different width is refused and writes nothing.
    for width in [4usize, 8, 256] {
        assert!(
            open(root, None, Some(width)).is_err(),
            "switched a published extent prefix to width {width}"
        );
        assert_eq!(read_extents(root), files, "a refusal wrote a file");
    }

    let mut again = bind(root, Plan::extents(2)).unwrap();
    let mut c = again.client();
    assert_eq!(
        c.tier_code().unwrap().created,
        0,
        "a rebound bind rewrote a file"
    );
    ready(&mut c, 16);
    assert_eq!(read_extents(root), files);
    again.stop();
}
