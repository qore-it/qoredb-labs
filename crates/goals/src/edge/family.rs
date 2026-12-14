//! Original-coordinate edits, plus an independent reference using byte splices.
use super::{BYTES, Grant, Result, VIEWS, WINDOW};
use crate::edge_space::{Run, View, validate};

pub const FAMILIES: [&str; 6] = ["One", "Spread", "Wide", "Twin", "Private", "Fresh"];
pub struct Family {
    pub views: Vec<View>,
    pub bodies: Vec<Vec<u8>>,
    pub(super) sources: Vec<Vec<u8>>,
}

pub fn generated(seed: u64) -> Vec<u8> {
    let mut data = crate::ingress::body(seed);
    data[4093..4098].copy_from_slice(b"ababa");
    data[8189..12289].fill(b'x');
    data
}

fn windows(runs: &[Run]) -> Vec<Vec<Run>> {
    let mut out = vec![];
    let mut at = 0;
    for &r in runs {
        let mut used = 0;
        while used < r.len {
            if at % WINDOW == 0 {
                out.push(Vec::new());
            }
            let len = (r.len - used).min((WINDOW - at % WINDOW) as u32);
            out.last_mut().unwrap().push(Run {
                source: r.source,
                start: r.start + used,
                len,
            });
            at += len as usize;
            used += len;
        }
    }
    out
}

impl Family {
    pub fn build(name: &str) -> Result<Self> {
        Self::seeded(name, 23)
    }
    pub fn seeded(name: &str, seed: u64) -> Result<Self> {
        let shifts = match name {
            "One" | "Private" | "Twin" => [1; 8],
            "Spread" => [1, 2, 4, 8, 16, 32, 64, 128],
            "Wide" => [1, 8, 32, 128, 256, 512, 1024, 2048],
            "Fresh" => [0; 8],
            _ => return Err("unknown edge fixture".into()),
        };
        let base = generated(seed);
        let mut sources = vec![base.clone()];
        let mut views = vec![];
        let mut bodies = vec![];
        for i in 0..VIEWS {
            let cohort = u32::from(name == "Private" && i >= 5);
            let mut data = base.clone();
            let mut runs = vec![];
            let full = |source: u32| Run {
                source,
                start: 0,
                len: BYTES as u32,
            };
            if i == 0 {
                runs.push(full(0));
            } else if name == "Fresh" {
                data = generated(seed.wrapping_add(i as u64));
                runs.push(full(sources.len() as u32));
                sources.push(data.clone());
            } else {
                let n = shifts[i - 1];
                let literal: Vec<_> = (0..n).map(|k| ((i * 37 + k * 83) % 251) as u8).collect();
                let edits = if name == "Twin" {
                    vec![
                        (1, 0, literal),
                        (4094, 1, vec![i as u8]),
                        (4095, 1, vec![255 - i as u8]),
                    ]
                } else {
                    vec![(1, 0, literal)]
                };
                data.truncate(BYTES - n);
                for (at, n, b) in edits.iter().rev() {
                    data.splice(*at..*at + *n, b.iter().copied());
                }
                let mut cursor = 0;
                for (at, remove, insert) in edits {
                    if at > cursor {
                        runs.push(Run {
                            source: 0,
                            start: cursor as u32,
                            len: (at - cursor) as u32,
                        });
                    }
                    runs.push(Run {
                        source: sources.len() as u32,
                        start: 0,
                        len: insert.len() as u32,
                    });
                    sources.push(insert);
                    cursor = at + remove;
                }
                runs.push(Run {
                    source: 0,
                    start: cursor as u32,
                    len: (BYTES - n - cursor) as u32,
                });
            }
            let flat: Vec<_> = runs
                .iter()
                .flat_map(|r| {
                    sources[r.source as usize][r.start as usize..(r.start + r.len) as usize]
                        .iter()
                        .copied()
                })
                .collect();
            if data.len() != BYTES || flat != data {
                return Err("source/reference disagreement".into());
            }
            views.push(View {
                cohort,
                windows: windows(&runs),
            });
            bodies.push(data);
        }
        validate(&views)?;
        Ok(Self {
            views,
            bodies,
            sources,
        })
    }

    pub fn grant(&self, view: usize) -> Grant {
        Grant::fixture(view, self.views[view].cohort)
    }

    pub fn page(&self, view: usize, page: usize) -> &[u8] {
        &self.bodies[view][page * WINDOW..((page + 1) * WINDOW).min(BYTES)]
    }

    pub fn standalone(&self) -> Self {
        Self {
            views: self
                .views
                .iter()
                .enumerate()
                .map(|(i, v)| View {
                    cohort: v.cohort,
                    windows: windows(&[Run {
                        source: i as u32,
                        start: 0,
                        len: BYTES as u32,
                    }]),
                })
                .collect(),
            bodies: self.bodies.clone(),
            sources: self.bodies.clone(),
        }
    }
}
