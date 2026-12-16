//! Assemble the checked renewal price from the arm, the input and the plans.
mod blocks;
mod notes;
mod screens;

use super::Input;
use super::arithmetic::Res;
use super::arm::Arm;
use super::plans::Prices;
use screens::Screens;
use serde_json::{Map, Value, json};

pub(super) const RESULT_SCHEMA: &str = "qoredb-goals/renewal-restart-price/v1";
pub(super) const UTILIZATION: u64 = 80;

pub(super) fn render(arm: &Arm, input: &Input, prices: &Prices) -> Res<Value> {
    let screens = Screens::read(arm)?;
    let verified = &prices.verified;
    let mut out = Map::new();
    out.insert("schema".into(), json!(RESULT_SCHEMA));
    out.insert("planning_only".into(), json!(true));
    out.insert("qualification_evidence".into(), json!(false));
    out.insert("deployment_effect".into(), json!("none"));
    out.insert("manifest_sha256".into(), json!(arm.manifest));
    out.insert("groups".into(), json!(arm.groups));
    out.insert("required".into(), json!(arm.required));
    out.insert("slots".into(), json!(arm.slots));
    out.insert("normal_shared_bps".into(), json!(prices.normal.shared));
    out.insert("verified_restart_shared_bps".into(), json!(verified.shared));
    out.insert("full_restart_shared_bps".into(), json!(prices.full.shared));
    out.insert("link_bps".into(), json!(verified.link));
    out.insert(
        "fits_with_headroom".into(),
        json!(screens.fits_at_1x(verified)),
    );
    out.insert(
        "fits_at_150_percent".into(),
        json!(screens.fits_at_150(verified)),
    );
    out.insert(
        "fits_at_equal_cost".into(),
        json!(screens.fits_at_equal_cost(verified, arm.groups)),
    );
    out.insert(
        "fits_slow_link".into(),
        json!(screens.fits_slow_link(verified)),
    );
    out.insert("plans".into(), blocks::plans(arm, prices, &screens));
    out.insert("charges".into(), blocks::charges(arm, input, prices));
    out.insert("point".into(), blocks::point(arm, input, prices));
    out.insert("interrupt".into(), blocks::interrupt(arm, input, prices)?);
    out.insert("full_restart".into(), blocks::full_restart(input, prices)?);
    out.insert(
        "ordinary_targeted".into(),
        blocks::ordinary(arm, input, prices)?,
    );
    out.insert("validation".into(), blocks::validation(arm, input, prices));
    out.insert("retained".into(), blocks::retained(arm, input, prices)?);
    out.insert("cold_page".into(), blocks::cold_page(prices, &screens)?);
    out.insert(
        "screens".into(),
        blocks::screens(arm, input, prices, &screens)?,
    );
    out.insert("domain".into(), blocks::domain(arm));
    out.insert("workers".into(), blocks::workers(arm, input)?);
    out.insert("control".into(), blocks::control(arm, &screens));
    out.insert("budget".into(), arm.budget.clone());
    out.insert("evidence".into(), blocks::evidence(arm));
    out.insert("assumptions".into(), json!(notes::ASSUMPTIONS));
    out.insert("formulas".into(), json!(notes::FORMULAS));
    out.insert("omissions".into(), json!(notes::OMISSIONS));
    out.insert(
        "counterexamples".into(),
        json!(notes::counterexamples(arm, input, prices, &screens)?),
    );
    Ok(Value::Object(out))
}
