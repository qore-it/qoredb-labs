//! Integer costs for one six-stripe cycle and a D062 rate block.
use super::*;

pub(super) const PACKET: u128 = 4096;
pub(super) const FRAME: u128 = 4160;
pub(super) const UNIT: u128 = 16 * PACKET;
pub(super) const CYCLE: u128 = 6 * UNIT;

#[derive(Clone, Copy, Serialize, Debug, PartialEq, Eq)]
pub(super) struct Route {
    pub groups: usize,
    pub rotate: bool,
}

impl Route {
    pub const ALL: [Self; 5] = [
        Self {
            groups: 0,
            rotate: false,
        },
        Self {
            groups: 1,
            rotate: false,
        },
        Self {
            groups: 1,
            rotate: true,
        },
        Self {
            groups: 2,
            rotate: false,
        },
        Self {
            groups: 2,
            rotate: true,
        },
    ];

    pub fn key(self) -> &'static str {
        match (self.groups, self.rotate) {
            (0, _) => "direct",
            (1, false) => "one-fixed",
            (1, true) => "one-cycle",
            (2, false) => "two-fixed",
            (2, true) => "two-cycle",
            _ => unreachable!(),
        }
    }

    pub fn graph(self) -> Graph {
        let mut packets = [[0u128; 7]; 6];
        let mut operations = [0; 7];
        for step in 0..6 {
            for role in 0..6 {
                let node = |i| if self.rotate { (step + i) % 6 } else { i };
                let src = node(role);
                let dest = match self.groups {
                    0 => 6,
                    1 => node(0),
                    2 => node(role / 3 * 3),
                    _ => unreachable!(),
                };
                operations[src] += 8 * PACKET;
                operations[dest] += 16 * 8 * PACKET;
                if src == dest {
                    packets[dest][6] += 16;
                } else {
                    packets[src][dest] += 8;
                }
            }
            operations[6] += UNIT * (1 + u128::from(self.groups == 2));
        }
        for (src, arcs) in packets.iter().enumerate() {
            for (dest, &n) in arcs.iter().enumerate() {
                operations[src] += n * FRAME;
                operations[dest] += n * FRAME;
            }
        }
        // Reserve inputs, both ends of every hop, intermediate results, output and readback.
        let packet_count: u128 = packets.iter().flatten().sum();
        let scratch_bytes =
            3 * CYCLE + 2 * FRAME * packet_count + (2 + self.groups as u128) * CYCLE;
        Graph {
            route: self,
            packets,
            operations,
            scratch_bytes,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Graph {
    pub route: Route,
    pub packets: [[u128; 7]; 6],
    pub operations: [u128; 7],
    pub scratch_bytes: u128,
}

#[derive(Debug, Serialize, PartialEq, Eq, Clone)]
pub(super) struct Traffic {
    pub block: u128,
    pub cycles: u128,
    pub retry_cycles: u128,
    pub extra_target: u128,
    pub donor: [u128; 6],
    pub tx: [u128; 6],
    pub rx: [u128; 6],
    pub cpu: [u128; 7],
    pub ingress: u128,
    pub fabric: u128,
}

impl Graph {
    pub fn traffic(&self, card: &frontier_space::Card, p: &Plan64) -> Result<Traffic> {
        let cycles = card.cold_repair.div_ceil(CYCLE);
        let retry_cycles = cycles.div_ceil(p.retry_every.into());
        let count = cycles + retry_cycles;
        let hot = card.hot_repair.div_ceil(2);
        let mut ingress = 2 * hot;
        let mut tx = [0; 6];
        let mut rx = [0; 6];
        let mut donor = [CYCLE / 2 * count; 6];
        let mut cpu = self.operations.map(|work| work * count);
        for (i, row) in self.packets.iter().enumerate() {
            if i < 2 {
                donor[i] += hot;
                tx[i] += hot;
                cpu[i] += hot * 2;
                cpu[6] += hot * 2;
            }
            for (j, n) in row.iter().enumerate() {
                let bytes = n * count * FRAME;
                tx[i] += bytes;
                if j == 6 {
                    ingress += bytes;
                } else {
                    rx[j] += bytes;
                }
            }
        }
        let fabric = tx.iter().sum();
        let t = Traffic {
            block: card.repair,
            cycles,
            retry_cycles,
            donor,
            tx,
            rx,
            cpu,
            ingress,
            fabric,
            extra_target: count * CYCLE - card.cold_repair,
        };
        check(
            t.fabric == ingress + rx.iter().sum::<u128>(),
            "unpaid relay hop",
        )?;
        Ok(t)
    }
}
