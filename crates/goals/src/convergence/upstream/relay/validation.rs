use super::binding::{PartialHeader, RepairAuthorization, SourcePackets};
use super::plan::{OperatorMatrix, TrustedPlan};
use super::{HELPERS, NODES, PACKET_BYTES, RelayError, Result, Route, TARGET_ROWS, VerifiedTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExpectedPartial {
    pub donor: usize,
    pub contributors: Vec<usize>,
}

pub(crate) fn cyclic_order(
    helpers: &[usize; HELPERS],
    rotation: usize,
) -> Result<[usize; HELPERS]> {
    if rotation >= HELPERS {
        return Err(RelayError::Invalid(format!(
            "rotation {rotation} is outside 0..{HELPERS}"
        )));
    }
    let mut order = [0usize; HELPERS];
    for (position, slot) in order.iter_mut().enumerate() {
        *slot = helpers[(position + rotation) % HELPERS];
    }
    Ok(order)
}

pub(crate) fn expected_partials(
    authority: &RepairAuthorization,
    route: Route,
    rotation: usize,
) -> Result<Vec<ExpectedPartial>> {
    let order = cyclic_order(&authority.helpers, rotation)?;
    match route {
        Route::Direct => Err(RelayError::Invalid(
            "direct route has no upstream partial".into(),
        )),
        Route::OneCombiner => Ok(vec![ExpectedPartial {
            donor: order[0],
            contributors: order.to_vec(),
        }]),
        Route::SplitTwo => Ok(vec![
            ExpectedPartial {
                donor: order[0],
                contributors: order[..3].to_vec(),
            },
            ExpectedPartial {
                donor: order[3],
                contributors: order[3..].to_vec(),
            },
        ]),
    }
}

pub(crate) fn validate_authority_shape(authority: &RepairAuthorization) -> Result<()> {
    if authority.target_node >= NODES {
        return Err(RelayError::Invalid(format!(
            "target node {} is out of range",
            authority.target_node
        )));
    }
    if authority.helpers.iter().any(|&helper| helper >= NODES)
        || authority.helpers.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(RelayError::Invalid(
            "authorized helpers must be sorted unique nodes".into(),
        ));
    }
    if authority.helpers.contains(&authority.target_node) {
        return Err(RelayError::Unauthorized(
            "target node cannot be a contributing helper".into(),
        ));
    }
    if authority.target.is_empty() || authority.block.is_empty() || authority.source.is_empty() {
        return Err(RelayError::Invalid(
            "target, block and source identities must be nonempty".into(),
        ));
    }
    if authority.bytes != PACKET_BYTES {
        return Err(RelayError::Invalid(
            "authorized packet width is not 4096 bytes".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_authority(
    plan: &TrustedPlan,
    authority: &RepairAuthorization,
    source: &SourcePackets,
) -> Result<()> {
    authority.matches_plan(plan)?;
    validate_authority_shape(authority)?;
    if source.helpers() != authority.helpers {
        return Err(RelayError::Unauthorized(
            "source helpers do not match the authorization".into(),
        ));
    }
    let bit = authority.target_node / 2;
    if source
        .rows()
        .iter()
        .any(|row| (row >> bit) & 1 != authority.target_node % 2)
    {
        return Err(RelayError::Unauthorized(
            "rows do not select the lost node".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_full(
    plan: &TrustedPlan,
    authority: &RepairAuthorization,
    source: &SourcePackets,
    operator: &OperatorMatrix,
    rotation: usize,
) -> Result<()> {
    validate_authority(plan, authority, source)?;
    if operator.sha256() != authority.operator_sha256.as_str()
        || operator.sha256() != plan.operator_sha256()
    {
        return Err(RelayError::Operator(
            "operator matrix does not match the anchored plan".into(),
        ));
    }
    if rotation >= HELPERS {
        return Err(RelayError::Invalid(format!(
            "rotation {rotation} is outside 0..{HELPERS}"
        )));
    }
    Ok(())
}

pub(crate) fn seal_target(
    plan: &TrustedPlan,
    authority: &RepairAuthorization,
    rows: Vec<Vec<u8>>,
) -> Result<VerifiedTarget> {
    authority.matches_plan(plan)?;
    if rows.len() != TARGET_ROWS || rows.iter().any(|row| row.len() != PACKET_BYTES) {
        return Err(RelayError::Corrupt(
            "reconstructed target has the wrong row shape".into(),
        ));
    }
    for (row, packet) in rows.iter().enumerate() {
        plan.manifest()
            .check_packet(authority.target_node, row, packet)
            .map_err(|error| {
                RelayError::Manifest(format!("target row {row} failed verification: {error}"))
            })?;
    }
    Ok(VerifiedTarget {
        authorization: authority.clone(),
        rows,
    })
}

pub(crate) fn check_binding(authority: &RepairAuthorization, header: &PartialHeader) -> Result<()> {
    if header.generation != authority.generation
        || header.attempt != authority.attempt
        || header.cut != authority.cut
    {
        return Err(RelayError::Stale(format!(
            "partial version {}/{}/{} does not match {}/{}/{}",
            header.generation,
            header.attempt,
            header.cut,
            authority.generation,
            authority.attempt,
            authority.cut
        )));
    }
    if header.plan_sha256.as_str() != authority.plan_sha256.as_str()
        || header.manifest_sha256.as_str() != authority.manifest_sha256.as_str()
        || header.target_node != authority.target_node
        || header.target.as_str() != authority.target.as_str()
        || header.block.as_str() != authority.block.as_str()
        || header.source.as_str() != authority.source.as_str()
        || header.helpers != authority.helpers
        || header.operator_sha256.as_str() != authority.operator_sha256.as_str()
        || header.bytes != authority.bytes
    {
        return Err(RelayError::Unauthorized(
            "partial binding does not match the authorization".into(),
        ));
    }
    if header.donor >= NODES {
        return Err(RelayError::Unauthorized(
            "partial donor is out of range".into(),
        ));
    }
    Ok(())
}
