use super::binding::{Partial, PartialHeader, RepairAuthorization, SourcePackets};
use super::gf;
use super::meter::Meter;
use super::plan::{OperatorMatrix, TrustedPlan};
use super::receiver::PartialReceiver;
use super::validation::{
    cyclic_order, expected_partials, seal_target, validate_authority, validate_full,
};
use super::{
    HELPERS, INPUT_PACKETS, NODES, PACKET_BYTES, PACKETS_PER_HELPER, RelayError, Result, Route,
    TARGET_ROWS, VerifiedTarget,
};

pub fn verify_source(
    plan: &TrustedPlan,
    authority: &RepairAuthorization,
    source: &SourcePackets,
) -> Result<()> {
    validate_authority(plan, authority, source)?;
    verify_set(plan, source, &authority.helpers)
}

fn verify_set(plan: &TrustedPlan, source: &SourcePackets, helpers: &[usize]) -> Result<()> {
    let rows = source.rows();
    for &helper in helpers {
        let slot = source.base_slot(helper)?;
        for (index, &row) in rows.iter().enumerate() {
            if let Err(error) =
                plan.manifest()
                    .check_packet(helper, row, source.packet(slot, index))
            {
                return Err(RelayError::Corrupt(format!(
                    "source packet {helper}/{row}: {error}"
                )));
            }
        }
    }
    Ok(())
}

fn apply_subset(
    operator: &OperatorMatrix,
    source: &SourcePackets,
    contributors: &[usize],
) -> Result<(Vec<Vec<u8>>, usize)> {
    let mut slots = Vec::with_capacity(contributors.len());
    let mut seen = [false; NODES];
    for &helper in contributors {
        if helper >= NODES || seen[helper] {
            return Err(RelayError::Invalid(
                "contributors must be unique valid helper nodes".into(),
            ));
        }
        seen[helper] = true;
        slots.push(source.base_slot(helper)?);
    }
    let mut rows = vec![vec![0u8; PACKET_BYTES]; TARGET_ROWS];
    let mut ops = 0usize;
    for (target, line) in operator.coefs().iter().enumerate() {
        for &slot in &slots {
            let start = slot * PACKETS_PER_HELPER;
            for (packet, &coefficient) in line[start..start + PACKETS_PER_HELPER].iter().enumerate()
            {
                if coefficient != 0 {
                    gf::xor_scaled(&mut rows[target], source.packet(slot, packet), coefficient);
                    ops += 1;
                }
            }
        }
    }
    Ok((rows, ops))
}

pub fn build_partial(
    plan: &TrustedPlan,
    authority: &RepairAuthorization,
    source: &SourcePackets,
    operator: &OperatorMatrix,
    route: Route,
    rotation: usize,
    group_index: usize,
) -> Result<Partial> {
    validate_full(plan, authority, source, operator, rotation)?;
    let expected = expected_partials(authority, route, rotation)?;
    let group = expected.get(group_index).ok_or_else(|| {
        RelayError::Invalid(format!(
            "partial group {group_index} is out of range for {}",
            route.name()
        ))
    })?;
    verify_set(plan, source, &group.contributors)?;
    let (rows, _) = apply_subset(operator, source, &group.contributors)?;
    let header = PartialHeader::bound(authority, group.donor, group.contributors.clone());
    Partial::new(header, rows)
}

pub fn run_route(
    plan: &TrustedPlan,
    authority: &RepairAuthorization,
    source: &SourcePackets,
    operator: &OperatorMatrix,
    route: Route,
    rotation: usize,
) -> Result<(VerifiedTarget, Meter)> {
    validate_full(plan, authority, source, operator, rotation)?;
    verify_source(plan, authority, source)?;
    let order = cyclic_order(&authority.helpers, rotation)?;
    let mut meter = Meter::new(route, rotation);
    for &helper in &authority.helpers {
        meter.donor_reads[helper] = PACKETS_PER_HELPER;
    }
    let source_checks = INPUT_PACKETS;
    match route {
        Route::Direct => {
            for &helper in &order {
                meter.tx[helper] += PACKETS_PER_HELPER;
            }
            meter.rx[authority.target_node] += INPUT_PACKETS;
            meter.data_packets = INPUT_PACKETS;
            meter.dest_packets = INPUT_PACKETS;
            let (rows, ops) = apply_subset(operator, source, &order)?;
            meter.total_nonzero_ops = ops;
            meter.max_node_nonzero_ops = ops;
            meter.combine_xor_packets = 0;
            meter.scratch_packets = TARGET_ROWS;
            meter.peak_scratch_packets = meter.scratch_packets;
            let target = seal_target(plan, authority, rows)?;
            meter.manifest_sha_checks = source_checks + TARGET_ROWS;
            meter.partial_sha_checks = 0;
            meter.seal();
            Ok((target, meter))
        }
        Route::OneCombiner => {
            let leader = order[0];
            for &sender in &order[1..] {
                meter.tx[sender] += PACKETS_PER_HELPER;
                meter.rx[leader] += PACKETS_PER_HELPER;
            }
            let expected = expected_partials(authority, route, rotation)?;
            let group = &expected[0];
            let (rows, ops) = apply_subset(operator, source, &group.contributors)?;
            meter.total_nonzero_ops = ops;
            meter.max_node_nonzero_ops = ops;
            let mut receiver = PartialReceiver::new(plan, authority.clone(), route, rotation)?;
            let partial = Partial::new(
                PartialHeader::bound(authority, group.donor, group.contributors.clone()),
                rows,
            )?;
            receiver.accept(partial)?;
            let target = receiver.finish()?;
            meter.tx[leader] += TARGET_ROWS;
            meter.rx[authority.target_node] += TARGET_ROWS;
            meter.data_packets = (HELPERS - 1) * PACKETS_PER_HELPER + TARGET_ROWS;
            meter.dest_packets = TARGET_ROWS;
            meter.combine_xor_packets = 0;
            meter.scratch_packets = 2 * TARGET_ROWS;
            meter.peak_scratch_packets = meter.scratch_packets;
            meter.partial_sha_checks = 1 + receiver.partial_checks();
            meter.manifest_sha_checks = source_checks + receiver.manifest_checks();
            meter.seal();
            Ok((target, meter))
        }
        Route::SplitTwo => {
            for (position, &sender) in order.iter().enumerate() {
                if position % 3 != 0 {
                    let leader = if position < 3 { order[0] } else { order[3] };
                    meter.tx[sender] += PACKETS_PER_HELPER;
                    meter.rx[leader] += PACKETS_PER_HELPER;
                }
            }
            let expected = expected_partials(authority, route, rotation)?;
            let mut receiver = PartialReceiver::new(plan, authority.clone(), route, rotation)?;
            let mut total_ops = 0usize;
            let mut max_ops = 0usize;
            let mut sender_checks = 0usize;
            for group in &expected {
                let (rows, ops) = apply_subset(operator, source, &group.contributors)?;
                total_ops += ops;
                max_ops = max_ops.max(ops);
                let partial = Partial::new(
                    PartialHeader::bound(authority, group.donor, group.contributors.clone()),
                    rows,
                )?;
                sender_checks += 1;
                receiver.accept(partial)?;
            }
            let target = receiver.finish()?;
            let leaders = [order[0], order[3]];
            for &leader in &leaders {
                meter.tx[leader] += TARGET_ROWS;
            }
            meter.rx[authority.target_node] += 2 * TARGET_ROWS;
            meter.data_packets = (HELPERS - 2) * PACKETS_PER_HELPER + 2 * TARGET_ROWS;
            meter.dest_packets = 2 * TARGET_ROWS;
            meter.total_nonzero_ops = total_ops;
            meter.max_node_nonzero_ops = max_ops;
            meter.combine_xor_packets = TARGET_ROWS;
            meter.scratch_packets = 3 * TARGET_ROWS;
            meter.peak_scratch_packets = meter.scratch_packets;
            meter.partial_sha_checks = sender_checks + receiver.partial_checks();
            meter.manifest_sha_checks = source_checks + receiver.manifest_checks();
            meter.seal();
            Ok((target, meter))
        }
    }
}
