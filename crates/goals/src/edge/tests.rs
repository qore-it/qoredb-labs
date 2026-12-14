use super::*;
use crate::edge_space::Space;

#[test]
fn every_view_and_tail_matches_across_placements() {
    for name in family::FAMILIES {
        let f = family::Family::build(name).unwrap();
        let p = Space::build(&f.views).unwrap().best(4608).unwrap();
        for bundling in [true, false] {
            let files = if bundling {
                bundle::build(&f, &p.masks, 4608).unwrap()
            } else {
                route::build(&f).unwrap()
            };
            for v in 0..VIEWS {
                let g = f.grant(v);
                let entry = &files.catalog[v * ENTRY..(v + 1) * ENTRY];
                let (start, n) = locate(g, entry, bundling).unwrap();
                let ticket = &files.directory[start..start + n];
                for page in 0..PAGES {
                    let loc = address(bundling, g, entry, ticket, page).unwrap();
                    let a = loc.index * loc.width;
                    let record = &files.records[a..a + loc.width];
                    assert_eq!(
                        answer(bundling, g, entry, ticket, page, record).unwrap(),
                        f.page(v, page)
                    );
                    assert!(
                        answer(
                            bundling,
                            Grant { revoked: true, ..g },
                            entry,
                            ticket,
                            page,
                            record
                        )
                        .is_err()
                    );
                }
            }
        }
    }
}

#[test]
fn admissions_reject_changed_bindings_and_siblings() {
    let f = family::Family::build("One").unwrap();
    let files = bundle::build(&f, &[511], 4608).unwrap();
    let mut body = files.records[4608 + 64..9216].to_vec();
    let check = |data: &[u8], dir: &[u8]| recover_one(data, dir, &files.catalog, 1, 1, false);
    assert_eq!(check(&body, &files.directory).unwrap(), f.page(1, 1));
    let mut d = files.directory.clone();
    d[ENTRY + 32] ^= 1;
    assert!(check(&body, &d).is_err());
    for i in [0, 65, 4132, 4543] {
        body[i] ^= 1;
        assert!(check(&body, &files.directory).is_err());
        body[i] ^= 1;
    }
    assert!(check(&body[1..], &files.directory).is_err());
    assert!(recover_one(&body, &files.directory, &files.catalog, 1, 2, false).is_err());
    assert!(recover_one(&body, &files.directory, &files.catalog, 1, 1, true).is_err());
    let private = family::Family::build("Private").unwrap();
    assert!(bundle::build(&private, &[511], 8192).is_err());
    assert!(bundle::build(&f, &[1, 511], 8192).is_err());
    assert!(bundle::build(&f, &[1], 8192).is_err());
}
