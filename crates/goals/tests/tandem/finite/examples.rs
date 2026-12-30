use serde_json::{Value, json};

use super::{count_fits, permutations};

pub(super) fn overlap() -> Value {
    let n = 2;
    let b = 1;
    let ids = [0b11u16, 0b11u16];
    let handles = [0b01u16, 0b01u16];
    let pages = 2;
    let all_overlap = (0..n).all(|i| (0..n).all(|h| (ids[i] & handles[h]) != 0));
    let k = count_fits(&ids, &handles, &permutations(n), b, pages);
    assert!(all_overlap);
    assert_eq!(k, 0);
    json!({
        "n": n, "capacity": b, "f": 2, "r": 1, "pages": pages,
        "id_pages": [[0, 1], [0, 1]], "handle_pages": [[0], [0]],
        "every_pair_overlaps": all_overlap, "covered": k
    })
}

pub(super) fn weaker() -> Value {
    let layout_ids = [0b11u16; 4];
    let layout_handles = [0b01u16, 0b01u16, 0b10u16, 0b10u16];
    let perms = permutations(4);
    let k_layout = count_fits(&layout_ids, &layout_handles, &perms, 2, 2);
    let naive_product = 2usize.pow(4) * 1usize.pow(4);
    assert_eq!(k_layout, 24);
    assert!(naive_product < k_layout as usize);

    let degree_bound = 1usize.pow(4) * 2usize.pow(4 / 2);
    assert_eq!(degree_bound, 4);
    assert!(degree_bound < k_layout as usize);

    let swapped_ids = [0b01u16, 0b01u16, 0b10u16, 0b10u16];
    let swapped_handles = [0b11u16; 4];
    let k_swapped = count_fits(&swapped_ids, &swapped_handles, &perms, 2, 2);
    let dropped_choices = 2usize.pow(4 / 2);
    assert_eq!(k_swapped, 24);
    assert!(dropped_choices < k_swapped as usize);

    json!({
        "naive_list_product": {
            "n": 4, "capacity": 2, "f": 2, "r": 1,
            "product": naive_product, "covered": k_layout,
            "fails": naive_product < k_layout as usize
        },
        "capacity_ignoring_degree": {
            "n": 4, "capacity": 2, "f": 2, "r": 1,
            "bound_without_capacity": degree_bound, "covered": k_layout,
            "fails": degree_bound < k_layout as usize
        },
        "dropped_choice_factor": {
            "n": 4, "capacity": 2, "f": 1, "r": 2,
            "bound_without_r_power": dropped_choices, "covered": k_swapped,
            "fails": dropped_choices < k_swapped as usize
        }
    })
}
