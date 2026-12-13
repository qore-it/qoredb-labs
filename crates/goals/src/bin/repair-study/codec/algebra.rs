use super::{ALL, Layout, gf};

#[test]
fn layout_order_matches_plan() {
    let plan: serde_json::Value = serde_json::from_slice(crate::SPEC).unwrap();
    assert_eq!(serde_json::to_value(ALL).unwrap(), plan["layouts"]);
    for layout in ALL {
        let json = serde_json::to_string(&layout).unwrap();
        assert_eq!(serde_json::from_str::<Layout>(&json).unwrap(), layout);
    }
}

#[test]
fn basis_vectors_match_rows_and_packet_sizes() {
    for layout in ALL {
        let k = layout.data_packets();
        assert_eq!(crate::EXTENT % k, 0);
        let rows = layout.rows();
        for j in 0..k {
            let mut input = vec![0; k * 2];
            input[2 * j] = 1;
            input[2 * j + 1] = 173;
            let encoded = layout.encode(&input).unwrap();
            for (zone, coefficients) in encoded.iter().zip(&rows) {
                assert_eq!(zone.len(), layout.zone_packets());
                assert_eq!(zone.len(), coefficients.len());
                for (packet, row) in zone.iter().zip(coefficients) {
                    assert_eq!(row.len(), k);
                    assert_eq!(packet, &[row[j], gf::mul(row[j], 173)]);
                }
            }
        }
    }
}

#[test]
fn access_vector_equations_hold_without_using_the_generator() {
    for k in 0..8 {
        let mut input = [0; 8];
        input[k] = 1;
        let zones = Layout::Access.encode(&input).unwrap();
        for r in 0..4 {
            let mut sum = 0;
            let mut weighted = 0;
            for (i, z) in zones.iter().enumerate() {
                sum ^= z[r][0];
                weighted ^= gf::mul((2 * i) as u8, z[r][0]);
                let bit = 1 << (i / 2);
                if (r & bit != 0) == (i % 2 == 1) {
                    weighted ^= z[r ^ bit][0];
                }
            }
            assert_eq!((sum, weighted), (0, 0));
        }
    }
}
