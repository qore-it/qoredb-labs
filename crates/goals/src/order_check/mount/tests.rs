use super::*;

#[test]
fn missing_data_pages_require_a_whole_basis_not_a_directory_credit() {
    let pages = [0, 0, 1, 2, 3, 4, 5];
    let live = [1, 3, 4, 5];
    let w = bill(&pages, &live, 4);
    assert_eq!((w.pages, w.decoded, w.physical), (7, 4, 19));
    assert_eq!(w.roles, [0, 6, 0, 5, 4, 4]);
    let mirror = bill(&pages, &[2], 1);
    assert_eq!(mirror.roles, [0, 0, 7, 0, 0, 0]);
    assert_eq!((mirror.pages, mirror.decoded, mirror.physical), (7, 0, 7));
}

#[test]
fn same_content_does_not_reuse_an_earlier_generation() {
    let domain = [9; 16];
    let history = file::oracle::image(domain, order::wave::Shape::Reply).unwrap();
    let x = oracle::build(domain, 3, 6, &history.records).unwrap();
    let y = oracle::build(domain, 3, 7, &history.records).unwrap();
    assert_eq!(x.packs, y.packs);
    assert_ne!(x.root, y.root);
    assert_eq!(x.root.len(), 4096);
    assert!(x.hit_pages.len() > history.facts.point_hits as usize);
    assert!(x.retry_pages.len() > 2 * 24);
}
