use super::clock::{Arm, Quote, evaluate_limit};
use super::input::{GridPoint, Row};
use super::*;
use crate::convergence::address::{EDIT_BYTES, PASSES, POINT_BYTES, TABLE_BYTES, VIEW_BYTES};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reader {
    View,
    Index,
    Copy,
    Fields,
    Wide,
    Extra,
}

impl Reader {
    const ALL: [(Self, &'static str); 6] = [
        (Self::View, "view"),
        (Self::Index, "index"),
        (Self::Copy, "copy"),
        (Self::Fields, "fields"),
        (Self::Wide, "wide"),
        (Self::Extra, "extra"),
    ];

    pub(super) fn row(self, original: &Row) -> Result<Row> {
        let mut row = original.clone();
        let h = row.h;
        let point = u64::from(matches!(row.label.as_str(), "Reply:1" | "Reply:2"));
        let useful = match h {
            16_384 => 9_440,
            20_480 => 15_104,
            _ => return Err(invalid("unpriced input tier")),
        };
        let inherited = 10 * h + 16_384 + useful + point * (472 + 40_960);
        check(row.online == inherited, "unexpected D068 reader charge")?;
        if self != Self::Copy {
            row.work = row
                .work
                .checked_sub(h + 4096)
                .ok_or_else(|| invalid("no local copy"))?;
        }
        let views = (1 + point * 8) * VIEW_BYTES;
        let (exchange, edits) = if self == Self::Wide {
            (views + 32768 + point * 8192, 28672 + point * 4096)
        } else {
            (views + h + point * POINT_BYTES, h + point * EDIT_BYTES)
        };
        let visits = match self {
            Self::View => 2 * useful,
            Self::Index => 2 * h + point * 40960,
            _ => edits + 3 * TABLE_BYTES + u64::from(self == Self::Extra) * h,
        };
        // D072's stream transform will remove 4H, leaving 2H stage and 2H retry.
        row.online = 8 * h + 16384 + PASSES * exchange + visits;
        Ok(row)
    }
}

fn tuple(p: &GridPoint) -> [u64; 4] {
    [p.check_ns, p.write_ns, p.bytes_ns, p.flight_ns]
}

fn headroom(rows: [&[Row]; 2], q: &Quote<'_>, local: u64) -> Result<Value> {
    let mut best = u64::MAX;
    let mut witness = Value::Null;
    for r in rows.into_iter().flatten() {
        let (t, c, d, e) = clock::coefficients(r, q.point, q.cold, q.arm, q.vote)?;
        let time = t + d * u128::from(local);
        let cpu = c + e * u128::from(local);
        let budget = u128::from(r.budget);
        check(
            time <= budget && cpu <= 4 * budget,
            "unfunded price witness",
        )?;
        let slack = (budget - time).min(4 * budget - cpu) / u128::from(r.count);
        let rate = q.point.bytes_ns;
        let online = r.online - 4 * r.h;
        let bytes = u64::try_from(slack).map_err(|_| invalid("slack overflow"))? * rate
            + online.next_multiple_of(rate)
            - online;
        if bytes < best {
            best = bytes;
            witness = json!({"label":r.label,"late":r.late,"count":r.count,
                "time_ns":time,"cpu_ns":cpu,"budget_ns":r.budget,
                "work":r.work,"online":online,"extra_bytes":bytes});
        }
    }
    for (n, expected) in [(best, true), (best + 1, false)] {
        let mut fits = true;
        for set in rows {
            let mut priced = set.to_vec();
            for row in &mut priced {
                row.online += n;
            }
            fits &= evaluate_limit(&priced, q)?.max_local_ns >= Some(local);
        }
        check(fits == expected, "incorrect spare-byte boundary")?;
    }
    Ok(witness)
}

pub(in crate::convergence) fn reprice(layout: &Value, priced: &[u8]) -> Result<Value> {
    check(
        digest_of(layout)? == LAYOUT_SPACE_SHA256 && sha256_hex(priced) == PRICES_SHA256,
        "changed address controls",
    )?;
    let data = input::parse_layout(layout)?;
    let cold = cold::reprice(priced)?;
    let mut groups = vec![];
    let mut fit = vec![];
    let mut grid = vec![];
    let mut thresholds = 0;
    for (reader, name) in Reader::ALL {
        for (&(g, pending), case) in &data.cases {
            let cold_fit = *cold
                .link_fits
                .get(&g)
                .ok_or_else(|| invalid("missing cold price"))?;
            let adjust = |rows: &[Row]| {
                rows.iter()
                    .map(|r| reader.row(r))
                    .collect::<Result<Vec<_>>>()
            };
            let early = adjust(&case.early)?;
            let late = adjust(&case.late)?;
            let mut joint = [[0usize; 4]; 3];
            let mut limits = vec![];
            let points: Vec<_> = case.points.iter().map(tuple).collect();
            if grid.is_empty() {
                grid = points.clone();
            }
            check(grid == points, "mismatched paired prices")?;
            for point in &case.points {
                for (v, vote) in VOTE_NS.into_iter().enumerate() {
                    let q = Quote {
                        point,
                        cold: &cold,
                        arm: Arm::Stream,
                        vote,
                        cold_fit,
                    };
                    let a = evaluate_limit(&early, &q)?;
                    let b = evaluate_limit(&late, &q)?;
                    thresholds += 2;
                    limits.push([a.max_local_ns, b.max_local_ns]);
                    for (i, local) in LOCAL_NS.into_iter().enumerate() {
                        if a.fits[i] && b.fits[i] {
                            joint[v][i] += 1;
                            let boundary = headroom([&early, &late], &q, local)?;
                            fit.push(json!({"arm":name,"g":g,"pending":pending,
                                "grid":tuple(point),"vote_ns":vote,"local_ns":local,
                                "limit_ns":a.max_local_ns.min(b.max_local_ns),"binding":boundary}));
                        }
                    }
                }
            }
            groups.push(
                json!({"arm":name,"g":g,"pending":pending,"cold_fit":cold_fit,
                "limits":limits,"joint":joint}),
            );
        }
    }
    check(
        thresholds == 20736 && groups.len() == 24,
        "incomplete address price search",
    )?;
    let admitted = fit
        .iter()
        .any(|f| f["arm"] == "fields" && f["pending"] == false);
    Ok(
        json!({"grid":grid,"votes":VOTE_NS,"local":LOCAL_NS,"groups":groups,
        "cold":cold.report, "table_reserve":8 * TABLE_BYTES,
        "summary":{"admitted":admitted,"thresholds":thresholds,"survivors":fit}}),
    )
}
