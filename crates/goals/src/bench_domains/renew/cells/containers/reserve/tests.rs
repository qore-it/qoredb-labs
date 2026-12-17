use super::*;

#[test]
fn shared_opens_never_hide_a_bad_link_or_a_cold_premium() {
    let scopes = json!({"mode":"range","lanes":4,"classes":[{"class":"group","grouping":[
        {"samples_per_binding":1,"with_conversion_bps":110},{"samples_per_binding":32,"with_conversion_bps":60}]}]});
    let points = json!({"mode":"range","lanes":4,"degraded_cold_data_bps":75,"byte_bps":50});
    let mut c =
        json!({"link_screen":true,"shared_bps":130,"extra_audit_bps":5,"extra_conversion_bps":15});
    let rows = joint(&c, &scopes, &points, 100).unwrap();
    assert_eq!(rows[0]["cold_bps"], 155);
    assert_eq!(rows[1]["byte_fits"], true);
    assert_eq!(rows[1]["cold_bps"], 105);
    assert_eq!(rows[1]["cold_fits"], false);
    c["link_screen"] = json!(false);
    assert_eq!(
        joint(&c, &scopes, &points, 200).unwrap()[1]["cold_fits"],
        false
    );
    c["shared_bps"] = json!(129);
    assert!(joint(&c, &scopes, &points, 200).is_err());
}

fn piece(bits: u8, bytes: u64) -> Piece {
    Piece {
        slots: std::array::from_fn(|g| 2 * g + usize::from((bits >> g) & 1)),
        bytes,
    }
}

#[test]
fn whole_ranges_cannot_spend_fractional_leftover_space() {
    let items: Vec<_> = (0..128).map(|i| piece(i % 16, 10)).collect();
    assert_eq!(floor(&items, 249), (32, 320));
    let chosen = admit(&items, 249, 0..items.len());
    assert_eq!(chosen.iter().filter(|&&s| s).count(), 32);
    assert_eq!(floor(&items, 320), (0, 0));
    assert!(relieve(&items, 320).unwrap().iter().all(|&v| !v));
}

#[test]
fn small_exhaustive_covers_bound_the_greedy_schedules() {
    for bits in 0..32u8 {
        let items: Vec<_> = (0..6u8)
            .map(|i| piece(bits.wrapping_mul(i), u64::from((bits + i) % 5 + 1)))
            .collect();
        let cap = 7;
        let (n, bytes) = floor(&items, cap);
        let feasible = |reserved: &[bool]| {
            let mut keep = Vec::new();
            for (p, cut) in items.iter().zip(reserved) {
                if !cut {
                    keep.push(Piece {
                        slots: p.slots,
                        bytes: p.bytes,
                    })
                }
            }
            peak(&matrix(&keep)) <= cap
        };
        for mask in 0..64u8 {
            let set: Vec<_> = (0..6).map(|i| mask & (1 << i) != 0).collect();
            if feasible(&set) {
                assert!(mask.count_ones() as usize >= n);
                let retained = items
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| set[*i])
                    .map(|(_, p)| p.bytes)
                    .sum::<u64>();
                assert!(retained >= bytes);
            }
        }
        assert!(feasible(&admit(&items, cap, 0..6)));
        assert!(feasible(&relieve(&items, cap).unwrap()));
    }
}

#[test]
fn independent_reserve_pays_for_audit_growth_and_its_own_links() {
    let items = [piece(0, 6), piece(0, 7), piece(0, 8)];
    let mut budget = Limits {
        history: 100,
        logical: 10,
        repair: 10,
        audit: 20,
        growth: 5,
        slow: 6,
        fast: 21,
        shared: 38,
        control: 1,
    };
    let evaluate = |limits: &Limits| {
        limits
            .evaluate(&items, &[false, true, true], "test")
            .unwrap()
    };
    let costs = evaluate(&budget);
    assert_eq!(costs["extra_bytes"], 15);
    assert_eq!(costs["slow_peak_bps"], 6);
    assert_eq!(costs["fast_peak_bps"], 21);
    assert_eq!(costs["reserve_peak_bps"], 8);
    assert_eq!(costs["without_reserve_link_screen"], false);
    assert_eq!(costs["link_screen"], true);
    assert_eq!(costs["extra_conversion_bps"], 30);
    assert_eq!(costs["extra_audit_bps"], 8);
    assert_eq!(costs["shared_bps"], 39);
    assert_eq!(costs["joint_byte_screen"], false);
    budget.shared = 39;
    assert_eq!(evaluate(&budget)["joint_byte_screen"], true);
    budget.fast = 20;
    assert_eq!(evaluate(&budget)["joint_byte_screen"], false);
}
