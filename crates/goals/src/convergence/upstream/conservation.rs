//! Independent closed-form checks for the D064 upstream traffic graph and bill.
use super::*;

#[cfg(test)]
mod tests;

fn uadd(a: u128, b: u128) -> Result<u128> {
    a.checked_add(b)
        .ok_or_else(|| invalid("upstream conservation overflow"))
}

fn umul(a: u128, b: u128) -> Result<u128> {
    a.checked_mul(b)
        .ok_or_else(|| invalid("upstream conservation overflow"))
}

fn usum(values: impl IntoIterator<Item = u128>) -> Result<u128> {
    values.into_iter().try_fold(0u128, uadd)
}

type Packets = [[u128; 7]; 6];

pub(super) fn endpoints(
    s: &super::super::plan::Scenario,
    service: ports::Service,
    bill: &traffic::Traffic,
    order: u64,
    quotes: &[ports::Reservation; 2],
) -> Result<()> {
    let scale = u128::from(s.pb) * u128::from(s.capacity_pct);
    let reserved = if service.shared_gbps.is_some() {
        u128::from(order)
    } else {
        0
    };
    let ingress = (18_000_000 * scale).min(
        service
            .shared_gbps
            .map_or(u128::MAX, |g| u128::from(g) * 100_000_000),
    );
    for (i, q) in quotes.iter().enumerate() {
        check(
            q.ingress_cap == ingress && q.shared_order == reserved,
            "target port or order allocation changed",
        )?;
        let slow = if i == 0 {
            u128::from(s.helper_pct)
        } else {
            100
        };
        let ports = (0..6)
            .map(|j| {
                let cap = (80_000 * scale * if j == 5 { slow } else { 100 }).min(10_000_000_000);
                (cap, bill.tx[j] + bill.rx[j])
            })
            .collect::<Vec<_>>();
        let cpu = bill
            .cpu
            .map(|ops| (u128::from(service.cpu_bps) / 5 * 4, ops));
        let switch = [(
            u128::from(service.fabric_gbps) * 100_000_000 - reserved,
            bill.fabric,
        )];
        for (limit, rows) in [
            (q.port, ports.as_slice()),
            (q.cpu, cpu.as_slice()),
            (q.switched, switch.as_slice()),
        ] {
            let cost = |work: u128| (work * limit.restored_per_s).div_ceil(bill.block);
            let next = |work: u128| (work * (limit.restored_per_s + 1)).div_ceil(bill.block);
            let blocker = rows
                .iter()
                .position(|&(cap, w)| next(w) > cap)
                .ok_or_else(|| invalid("no limiting endpoint"))?;
            check(
                rows.iter().all(|&(cap, w)| cost(w) <= cap)
                    && rows[blocker] == (limit.capacity, limit.work)
                    && (limit.member == blocker || rows.len() == 1 && limit.member == 6),
                "another endpoint is unfunded",
            )?;
        }
    }
    Ok(())
}

fn expected_packets(route: traffic::Route) -> Result<Packets> {
    let mut packets = [[0u128; 7]; 6];
    match (route.groups, route.rotate) {
        (0, false) => {
            for row in &mut packets {
                row[6] = 48;
            }
        }
        (1, false) => {
            packets[0][6] = 96;
            for row in &mut packets[1..] {
                row[0] = 48;
            }
        }
        (1, true) => {
            for (i, row) in packets.iter_mut().enumerate() {
                for (j, cell) in row[..6].iter_mut().enumerate() {
                    if i != j {
                        *cell = 8;
                    }
                }
                row[6] = 16;
            }
        }
        (2, false) => {
            packets[0][6] = 96;
            packets[3][6] = 96;
            packets[1][0] = 48;
            packets[2][0] = 48;
            packets[4][3] = 48;
            packets[5][3] = 48;
        }
        (2, true) => {
            for (i, row) in packets.iter_mut().enumerate() {
                row[(i + 5) % 6] = 16;
                row[(i + 4) % 6] = 16;
                row[6] = 32;
            }
        }
        _ => return Err(invalid("unknown upstream route")),
    }
    Ok(packets)
}

fn expected_operations(route: traffic::Route, packets: &Packets) -> Result<[u128; 7]> {
    let mut ops = [0u128; 7];
    for op in &mut ops[..6] {
        *op = 48 * traffic::PACKET;
    }
    let dense = 16 * 8 * traffic::PACKET;
    match (route.groups, route.rotate) {
        (0, false) => ops[6] += 36 * dense,
        (1, false) => ops[0] += 36 * dense,
        (1, true) | (2, true) => {
            for op in &mut ops[..6] {
                *op += 6 * dense;
            }
        }
        (2, false) => {
            ops[0] += 18 * dense;
            ops[3] += 18 * dense;
        }
        _ => return Err(invalid("unknown upstream route")),
    }
    ops[6] += 6 * traffic::UNIT * (1 + u128::from(route.groups == 2));
    for src in 0..6 {
        let sent: u128 = packets[src].iter().sum();
        ops[src] += sent * traffic::FRAME;
    }
    for dest in 0..7 {
        let received: u128 = packets.iter().map(|row| row[dest]).sum();
        ops[dest] += received * traffic::FRAME;
    }
    Ok(ops)
}

pub fn check_traffic(
    graph: &traffic::Graph,
    card: &frontier_space::Card,
    p: &Plan64,
    bill: &traffic::Traffic,
) -> Result<()> {
    let packets = expected_packets(graph.route)?;
    for (src, row) in packets.iter().enumerate() {
        for (dest, &expected) in row.iter().enumerate() {
            if src == dest {
                check(graph.packets[src][dest] == 0, "upstream self edge")?;
            }
            check(
                graph.packets[src][dest] == expected,
                "upstream packet edge mismatch",
            )?;
        }
    }
    let packet_count = usum(packets.iter().flatten().copied())?;
    let ops = expected_operations(graph.route, &packets)?;
    check(graph.operations == ops, "upstream compute mismatch")?;
    let scratch = uadd(
        umul(5 + graph.route.groups as u128, traffic::CYCLE)?,
        umul(2 * traffic::FRAME, packet_count)?,
    )?;
    check(
        graph.scratch_bytes == scratch,
        "upstream working set mismatch",
    )?;
    check(p.retry_every > 0, "invalid retry interval")?;
    check(
        uadd(card.hot_repair, card.cold_repair)? == card.repair,
        "repair block does not cover hot and cold rates",
    )?;
    let cycles = card.cold_repair.div_ceil(traffic::CYCLE);
    let retry_cycles = cycles.div_ceil(p.retry_every.into());
    let count = uadd(cycles, retry_cycles)?;
    let hot = card.hot_repair.div_ceil(2);
    let hot_twice = umul(2, hot)?;
    let half_cycle = umul(traffic::CYCLE / 2, count)?;
    let mut donor = [0u128; 6];
    let mut tx = [0u128; 6];
    let mut rx = [0u128; 6];
    let mut ingress = hot_twice;
    for i in 0..6 {
        let extra = if i < 2 { hot } else { 0 };
        donor[i] = uadd(half_cycle, extra)?;
        let mut sent = extra;
        for j in 0..7 {
            let bytes = umul(umul(packets[i][j], count)?, traffic::FRAME)?;
            sent = uadd(sent, bytes)?;
            if j == 6 {
                ingress = uadd(ingress, bytes)?;
            } else {
                rx[j] = uadd(rx[j], bytes)?;
            }
        }
        tx[i] = sent;
    }
    let mut cpu = [0u128; 7];
    for i in 0..7 {
        cpu[i] = umul(ops[i], count)?;
    }
    cpu[0] = uadd(cpu[0], hot_twice)?;
    cpu[1] = uadd(cpu[1], hot_twice)?;
    cpu[6] = uadd(cpu[6], umul(2, hot_twice)?)?;
    let fabric = usum(tx.iter().copied())?;
    let extra_target = umul(count, traffic::CYCLE)?
        .checked_sub(card.cold_repair)
        .ok_or_else(|| invalid("upstream conservation underflow"))?;
    check(bill.block == card.repair, "upstream block mismatch")?;
    check(bill.cycles == cycles, "upstream cold round mismatch")?;
    check(
        bill.retry_cycles == retry_cycles,
        "upstream retry round mismatch",
    )?;
    check(
        bill.extra_target == extra_target,
        "upstream whole-block mismatch",
    )?;
    check(bill.donor == donor, "upstream donor read mismatch")?;
    check(bill.tx == tx, "upstream transmit mismatch")?;
    check(bill.rx == rx, "upstream receive mismatch")?;
    check(bill.cpu == cpu, "upstream cpu mismatch")?;
    check(bill.ingress == ingress, "upstream ingress mismatch")?;
    check(bill.fabric == fabric, "upstream fabric mismatch")?;
    check(
        bill.fabric == usum(bill.tx.iter().copied())?,
        "upstream unaccounted transmit",
    )?;
    check(
        bill.fabric == uadd(bill.ingress, usum(bill.rx.iter().copied())?)?,
        "unpaid relay hop",
    )?;
    Ok(())
}
