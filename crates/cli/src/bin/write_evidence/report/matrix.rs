use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::{Cell, Config, OPS_CAP, Result, Study, load, trace};
use crate::write_evidence::correlate::{Joined, Window};

pub fn validate(study: &Study) -> Result<BTreeSet<PathBuf>> {
    let per_repeat = match study.schema.as_str() {
        "qoredb-write-study/v1" => 6,
        "qoredb-sync-load-study/v1" => 4,
        _ => return Err("expected a write or sync-load diagnostic report".into()),
    };
    if study.claim != "none" || study.promotion_eligible {
        return Err("expected a non-promotion diagnostic report".into());
    }
    let config = &study.config;
    if config.ops_per_cycle != 4
        || config.offered_cycles == 0
        || config.offered_cycles.saturating_mul(4) > OPS_CAP
        || config
            .initial_transactions
            .checked_add(config.offered_cycles)
            .is_none()
        || !(1..=100_000).contains(&config.paced_interval_us)
        || !(1..=20).contains(&config.repeats)
        || study.cells.len() != config.repeats as usize * per_repeat
    {
        return Err("invalid write diagnostic workload geometry".into());
    }
    let mut distinct = BTreeSet::new();
    let mut sidecars = BTreeSet::new();
    for cell in &study.cells {
        let name = match (per_repeat, cell.load_arm.as_deref()) {
            (4, Some(arm @ ("on" | "off"))) if cell.lane == "off" => {
                if let Some(load) = &cell.load
                    && (!load.file.is_absolute() || !sidecars.insert(load.file.clone()))
                {
                    return Err("missing unique competing-file path".into());
                }
                format!("{}_load_{arm}", cell.recovery_mode)
            }
            (6, None)
                if cell.load.is_none()
                    && matches!(cell.lane.as_str(), "inline" | "separate" | "off") =>
            {
                format!("{}_{}", cell.recovery_mode, cell.lane)
            }
            _ => return Err("invalid arm for the declared diagnostic matrix".into()),
        };
        if cell.repeat >= config.repeats
            || !matches!(cell.recovery_mode.as_str(), "scan" | "allocator_snapshot")
            || cell.cell != name
            || !distinct.insert((cell.repeat, cell.cell.as_str()))
        {
            return Err("missing, duplicate or malformed write diagnostic cell".into());
        }
    }
    Ok(sidecars)
}

pub fn exposure(
    cell: &Cell,
    config: &Config,
    evidence: &Path,
    window: Window,
    joined: &Joined,
    traces: &mut BTreeMap<PathBuf, Vec<trace::SyncCall>>,
) -> Result<load::Exposure> {
    let receipt = cell
        .load
        .as_ref()
        .ok_or_else(|| "missing competing-writer receipt".to_owned())?;
    let calls = traces
        .remove(&receipt.file)
        .ok_or_else(|| "missing trace for the competing file".to_owned())?;
    load::verify(
        cell.load_arm.as_deref().unwrap_or_default(),
        receipt,
        evidence,
        config.offered_cycles * config.ops_per_cycle * config.paced_interval_us,
        window,
        joined,
        &calls,
    )
}
