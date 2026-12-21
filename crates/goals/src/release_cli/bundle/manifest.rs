use super::*;

pub(super) fn assemble(
    files: &Files,
    id: &str,
    kind: &BundleKind<'_>,
) -> Result<(Vec<u8>, Package)> {
    revision(id)?;
    let (binary_pin, binary_bytes) = match kind {
        BundleKind::V1 => {
            for (name, bytes) in fixed_v1() {
                require(
                    files.get(name).is_some_and(|raw| raw.as_slice() == bytes),
                    "wrong release control or operator notice",
                )?;
            }
            let binary = files
                .get("qoredb")
                .ok_or_else(|| invalid("missing bundled executable"))?;
            (sha256_hex(binary), binary.len() as u64)
        }
        BundleKind::V2 {
            binary_sha256,
            binary_bytes,
            ..
        } => {
            require(
                !files.contains_key("qoredb") && !files.contains_key("CANDIDATE.md"),
                "evidence-only bundle must not contain an executable or legacy notice",
            )?;
            for (name, bytes) in fixed_v2() {
                require(
                    files.get(name).is_some_and(|raw| raw.as_slice() == bytes),
                    "wrong release control or operator notice",
                )?;
            }
            ((*binary_sha256).to_string(), *binary_bytes)
        }
    };
    if matches!(kind, BundleKind::V2 { .. }) {
        require(
            is_sha256(&binary_pin) && binary_bytes > 0,
            "invalid external executable metadata",
        )?;
    }
    let plan_raw = files
        .get("plan.json")
        .ok_or_else(|| invalid("missing release plan"))?;
    let plan = Plan::parse(plan_raw)?;
    let store_raw = files
        .get("store-report.json")
        .ok_or_else(|| invalid("missing store report"))?;
    let store = check_store::release::summary(&binary_pin, binary_bytes, store_raw)?;
    let performance_raw = files
        .get("performance-report.json")
        .ok_or_else(|| invalid("missing performance report"))?;
    let mut expected = paths();
    let performance =
        performance::release::summary(&binary_pin, binary_bytes, performance_raw, |path| {
            let name = expected
                .remove(path)
                .ok_or_else(|| invalid("unexpected or repeated performance path"))?;
            Ok(files[&name].clone())
        })?;
    require(
        expected.is_empty(),
        "not all paired performance evidence was checked",
    )?;
    let hashes = files
        .iter()
        .map(|(name, raw)| (name, json!({"sha256":sha256_hex(raw),"bytes":raw.len()})))
        .collect::<BTreeMap<_, _>>();
    let plan_sha256 = sha256_hex(plan_raw);
    let schema = match kind {
        BundleKind::V1 => SCHEMA_V1,
        BundleKind::V2 { .. } => SCHEMA_V2,
    };
    let mut manifest = json!({"schema":schema,"profile":PROFILE,
        "release_id":plan.name(),"version":env!("CARGO_PKG_VERSION"),"revision":id,
        "binary_sha256":binary_pin.clone(),"plan_sha256":plan_sha256.clone(),
        "target_logical_bytes":plan.target_logical_bytes,
        "store":store.clone(),"performance":performance.clone(),"files":hashes,
        "qualification_evidence":false,"production_approved":false,"deployment_authorized":false});
    let (source_sha256, source, source_name, binary_included) = match kind {
        BundleKind::V1 => (None, None, None, true),
        BundleKind::V2 {
            source_sha256,
            proposal,
            ..
        } => {
            let source = serde_json::to_value(&proposal.source)?;
            manifest["source_sha256"] = json!(source_sha256);
            manifest["source"] = source.clone();
            manifest["source_name"] = json!(proposal.name);
            manifest["binary_bytes"] = json!(binary_bytes);
            manifest["binary_included"] = json!(false);
            (
                Some((*source_sha256).to_string()),
                Some(source),
                Some(proposal.name.clone()),
                false,
            )
        }
    };
    let raw = serde_json::to_vec_pretty(&manifest)?;
    let candidate = Candidate {
        manifest_sha256: sha256_hex(&raw),
        binary_sha256: binary_pin,
        plan_sha256,
        store_passed: store["passed"] == true,
        performance_passed: performance["passed"] == true,
    };
    Ok((
        raw,
        Package {
            revision: id.to_string(),
            plan: plan_raw.clone(),
            candidate,
            store,
            performance,
            source_sha256,
            source,
            source_name,
            binary_bytes,
            binary_included,
        },
    ))
}
