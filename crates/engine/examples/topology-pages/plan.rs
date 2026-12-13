//! Binding to the frozen Topology 019 plan. The plan bytes are compiled in and
//! hashed, so a different plan cannot be silently substituted.

use serde_json::Value;

use crate::physical::{GUARD_BYTES, LOCATOR_BYTES, PACKET_BYTES, sha256_hex};
use crate::shapes::{COHORTS, PAGES, SHAPES};

pub const PLAN_BYTES: &[u8] = include_bytes!("../../../../docs/research/topology-plan.json");
pub const PROTOCOL_BYTES: &[u8] = include_bytes!("../../../../docs/research/topology-protocol.md");
pub const FROZEN_PLAN_SHA256: &str =
    "bac07cfb0467c7f596844c71431c8626a528a79c75f8ed8e26ab84d22c7a943b";

pub struct Plan {
    pub schema: String,
    pub task: String,
    pub failure_family: String,
    pub packet_bytes: usize,
    pub guard_bytes: usize,
    pub locator_bytes: usize,
    pub pages_per_shape: usize,
    pub cohorts: usize,
    pub shapes: Vec<String>,
    pub sha256: String,
    pub protocol_sha256: String,
}

fn field<'a>(root: &'a Value, key: &str) -> Result<&'a Value, String> {
    root.get(key)
        .ok_or_else(|| format!("frozen plan is missing {key}"))
}

fn usize_field(root: &Value, key: &str) -> Result<usize, String> {
    field(root, key)?
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| format!("frozen plan field {key} is not a count"))
}

fn string_field(root: &Value, key: &str) -> Result<String, String> {
    field(root, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("frozen plan field {key} is not a string"))
}

pub fn load() -> Result<Plan, String> {
    let sha256 = sha256_hex(PLAN_BYTES);
    if sha256 != FROZEN_PLAN_SHA256 {
        return Err(format!(
            "frozen plan digest {sha256} does not match {FROZEN_PLAN_SHA256}"
        ));
    }
    let root: Value =
        serde_json::from_slice(PLAN_BYTES).map_err(|err| format!("frozen plan parse: {err}"))?;
    let task = field(&root, "task")?;
    let shapes: Vec<String> = field(&root, "shapes")?
        .as_array()
        .ok_or("frozen plan shapes is not a list")?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "frozen plan shape is not a string".to_owned())
        })
        .collect::<Result<_, _>>()?;

    let plan = Plan {
        schema: string_field(&root, "schema")?,
        task: string_field(task, "task")?,
        failure_family: string_field(task, "failure_family")?,
        packet_bytes: usize_field(&root, "packet_bytes")?,
        guard_bytes: usize_field(&root, "guard_bytes")?,
        locator_bytes: usize_field(&root, "locator_bytes")?,
        pages_per_shape: usize_field(&root, "pages_per_shape")?,
        cohorts: usize_field(&root, "cohorts")?,
        shapes,
        sha256,
        protocol_sha256: sha256_hex(PROTOCOL_BYTES),
    };

    if plan.schema != "qoredb-topology/study/v1" {
        return Err(format!("unexpected plan schema {}", plan.schema));
    }
    if plan.packet_bytes != PACKET_BYTES {
        return Err(format!(
            "plan packet_bytes {} is not compiled in",
            plan.packet_bytes
        ));
    }
    if plan.guard_bytes != GUARD_BYTES {
        return Err("plan guard_bytes does not match the guard layout".into());
    }
    if plan.locator_bytes != LOCATOR_BYTES {
        return Err("plan locator_bytes does not match the locator layout".into());
    }
    if plan.pages_per_shape != PAGES || plan.cohorts != COHORTS {
        return Err("plan page or cohort counts are not compiled in".into());
    }
    let expected: Vec<String> = SHAPES.iter().map(|shape| shape.name().to_owned()).collect();
    if plan.shapes != expected {
        return Err(format!(
            "plan shapes {:?} are not the compiled shapes",
            plan.shapes
        ));
    }
    Ok(plan)
}
