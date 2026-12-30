//! Independent oracle for fragment completeness, application and recovery.

use super::evidence::{AttemptBinding, SplitError, SplitVote};
use super::history::WindowRecord;
use super::model::{Cluster, Recovery, SITES, Site};
use qoredb_goals::canonical::sha256_hex;

fn binding_ok(binding: &AttemptBinding) -> bool {
    binding.attempt != 0
        && binding.domain != 0
        && binding.term != 0
        && binding.stripes >= 3
        && binding.total != 0
        && usize::try_from(binding.total).is_ok_and(|total| total <= 8 * 1024 * 1024)
        && binding.record_sha256.len() == 64
        && binding
            .record_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
}

fn record_bound(record: &WindowRecord, binding: &AttemptBinding, expected: &WindowRecord) -> bool {
    record == expected
        && record.domain == binding.domain
        && record.term == binding.term
        && record.parent == binding.parent
        && record.policy == binding.policy
        && serde_json::to_vec(record).is_ok_and(|bytes| {
            bytes.len() == binding.total as usize && sha256_hex(&bytes) == binding.record_sha256
        })
}

fn site_complete(state: &Site, vote: &SplitVote) -> bool {
    let binding = &vote.binding;
    if !binding_ok(binding) {
        return false;
    }
    let stripes = binding.stripes as usize;
    if state.fragments.len() != stripes {
        return false;
    }
    let mut bytes = Vec::new();
    let mut offset = 0usize;
    for index in 0..stripes {
        let Some(Some(fragment)) = state.fragments.get(index) else {
            return false;
        };
        if fragment.binding != *binding
            || fragment.stripe as usize != index
            || fragment.offset as usize != offset
            || fragment.total != binding.total
            || fragment.payload.is_empty()
            || fragment.digest.len() != 64
            || sha256_hex(&fragment.payload) != fragment.digest
        {
            return false;
        }
        offset += fragment.payload.len();
        if offset > binding.total as usize {
            return false;
        }
        bytes.extend_from_slice(&fragment.payload);
    }
    offset == binding.total as usize
        && bytes.len() == binding.total as usize
        && sha256_hex(&bytes) == binding.record_sha256
        && serde_json::to_vec(&vote.record).is_ok_and(|expected| expected == bytes)
}

fn rival_complete(state: &Site, binding: &AttemptBinding) -> bool {
    if state.fragments.is_empty() || state.fragments.iter().any(Option::is_none) {
        return false;
    }
    let first = state.fragments[0].as_ref().unwrap();
    first.binding != *binding
        && state.fragments.iter().all(|fragment| {
            fragment
                .as_ref()
                .is_some_and(|value| value.binding == first.binding)
        })
}

fn valid_osel(selection: &super::model::Selection, binding: &AttemptBinding, site: usize) -> bool {
    selection.binding == *binding
        && selection.term == binding.term
        && selection.voters & !0b111 == 0
        && selection.voters.count_ones() >= 2
        && selection.voters & (1 << site) != 0
        && selection.applied & !selection.voters == 0
        && selection.applied & !0b111 == 0
}

pub fn application_order(cluster: &Cluster, vote: &SplitVote) -> Result<Vec<usize>, SplitError> {
    let binding = &vote.binding;
    if !binding_ok(binding) {
        return Err(SplitError::Mismatch);
    }
    if (0..SITES).any(|site| rival_complete(&cluster.sites[site], binding)) {
        return Err(SplitError::Mismatch);
    }
    let complete = (0..SITES)
        .filter(|&site| site_complete(&cluster.sites[site], vote))
        .collect::<Vec<_>>();
    if complete.len() < 2 {
        return Err(SplitError::Missing);
    }
    for (site, state) in cluster.sites.iter().enumerate() {
        if state.selection.is_some() && !complete.contains(&site) {
            return Err(SplitError::Mismatch);
        }
        if let Some(selection) = &state.selection
            && !valid_osel(selection, binding, site)
        {
            return Err(SplitError::Mismatch);
        }
    }
    let eligible = (0..SITES)
        .filter(|&site| {
            complete.contains(&site)
                && cluster.sites[site]
                    .selection
                    .as_ref()
                    .is_some_and(|selection| {
                        valid_osel(selection, binding, site) && selection.voters & (1 << site) != 0
                    })
        })
        .collect::<Vec<_>>();
    if eligible.len() < 2 {
        return Err(SplitError::Missing);
    }
    let eligible_mask = eligible.iter().fold(0u8, |mask, &site| mask | (1 << site));
    for (site, state) in cluster.sites.iter().enumerate() {
        if let Some(selection) = &state.selection
            && selection.applied & !eligible_mask != 0
        {
            return Err(SplitError::Mismatch);
        }
        if let Some(record) = &state.applied {
            let Some(selection) = &state.selection else {
                return Err(SplitError::Mismatch);
            };
            if selection.applied & (1 << site) == 0 || !record_bound(record, binding, &vote.record)
            {
                return Err(SplitError::Mismatch);
            }
        }
    }
    Ok(eligible)
}

fn union_valid(cluster: &Cluster, vote: &SplitVote, allowed: u8) -> bool {
    let binding = &vote.binding;
    if !binding_ok(binding) {
        return false;
    }
    let stripes = binding.stripes as usize;
    let survivors = (0..SITES)
        .filter(|&site| allowed & (1 << site) != 0)
        .collect::<Vec<_>>();
    let mut bytes = Vec::new();
    let mut offset = 0usize;
    for stripe in 0..stripes {
        let mut found = None;
        for &site in &survivors {
            let state = &cluster.sites[site];
            if let Some(fragment) = state.fragments.get(stripe).and_then(Option::as_ref)
                && fragment.binding == *binding
                && fragment.stripe as usize == stripe
                && fragment.offset as usize == offset
                && fragment.total == binding.total
                && !fragment.payload.is_empty()
                && fragment.digest.len() == 64
                && sha256_hex(&fragment.payload) == fragment.digest
            {
                found = Some(fragment);
                break;
            }
        }
        let Some(fragment) = found else {
            return false;
        };
        offset += fragment.payload.len();
        if offset > binding.total as usize {
            return false;
        }
        bytes.extend_from_slice(&fragment.payload);
    }
    offset == binding.total as usize
        && sha256_hex(&bytes) == binding.record_sha256
        && serde_json::to_vec(&vote.record).is_ok_and(|expected| expected == bytes)
}

pub fn recovery(
    cluster: &Cluster,
    vote: &SplitVote,
    lost: Option<usize>,
    current_policy: u64,
    current_term: u64,
) -> Recovery {
    let binding = &vote.binding;
    if !binding_ok(binding) {
        return Recovery::Refuse("binding".into());
    }
    if binding.policy != current_policy {
        return Recovery::Refuse("policy".into());
    }
    if binding.term < current_term {
        return Recovery::Refuse("stale".into());
    }
    if binding.term > current_term {
        return Recovery::Refuse("future".into());
    }
    let allowed = match lost {
        Some(site) if site < SITES => 0b111 & !(1 << site),
        Some(_) => return Recovery::Refuse("lost".into()),
        None => 0b111,
    };
    let survivors = (0..SITES)
        .filter(|&site| allowed & (1 << site) != 0)
        .collect::<Vec<_>>();
    for &site in &survivors {
        if rival_complete(&cluster.sites[site], binding) {
            return Recovery::Refuse("rival".into());
        }
    }
    let complete = survivors
        .iter()
        .copied()
        .filter(|&site| site_complete(&cluster.sites[site], vote))
        .collect::<Vec<_>>();
    let mut applied_sites = 0u8;
    let mut common_selection: Option<(u8, u8)> = None;
    for site in survivors {
        let state = &cluster.sites[site];
        let Some(selection) = &state.selection else {
            if state.applied.is_some() {
                return Recovery::Refuse("application".into());
            }
            continue;
        };
        if !valid_osel(selection, binding, site) || !complete.contains(&site) {
            return Recovery::Refuse("selection".into());
        }
        let mut claimed = selection.applied & allowed;
        while claimed != 0 {
            let other = claimed.trailing_zeros() as usize;
            claimed &= claimed - 1;
            let other_state = &cluster.sites[other];
            let Some(other_record) = &other_state.applied else {
                return Recovery::Refuse("application".into());
            };
            if !record_bound(other_record, binding, &vote.record) {
                return Recovery::Refuse("application".into());
            }
            let Some(other_selection) = &other_state.selection else {
                return Recovery::Refuse("application".into());
            };
            if !valid_osel(other_selection, binding, other)
                || other_selection.applied & (1 << other) == 0
            {
                return Recovery::Refuse("application".into());
            }
        }
        if selection.applied & (1 << site) != 0 {
            let Some(record) = &state.applied else {
                return Recovery::Refuse("application".into());
            };
            if !record_bound(record, binding, &vote.record) {
                return Recovery::Refuse("application".into());
            }
            match common_selection {
                None => common_selection = Some((selection.voters, selection.applied)),
                Some((voters, applied))
                    if voters != selection.voters || applied != selection.applied =>
                {
                    return Recovery::Refuse("selection".into());
                }
                Some(_) => (),
            }
            applied_sites |= 1 << site;
        } else if state.applied.is_some() {
            return Recovery::Refuse("application".into());
        }
    }
    if complete.len() >= 2 && applied_sites.count_ones() >= 2 {
        return Recovery::Serve { term: binding.term };
    }
    if !complete.is_empty() || union_valid(cluster, vote, allowed) {
        Recovery::ReAdopt { candidate: true }
    } else {
        Recovery::Refuse("incomplete".into())
    }
}
