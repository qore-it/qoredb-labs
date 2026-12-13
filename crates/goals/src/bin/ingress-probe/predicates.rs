//! Predicates a missing, substituted, stale or mismatched root must fail.

use qoredb_goals::ingress::{BODY_BYTES, Scope, Summary};

pub fn bind(root: &Summary, scope: Scope) -> Result<(), String> {
    if root.scope != scope {
        return Err("binding: wrong identity or epoch".into());
    }
    if root.start != 0 || root.len != BODY_BYTES as u32 {
        return Err("binding: wrong interval".into());
    }
    if root.count > root.len.saturating_sub(2) {
        return Err("binding: impossible count".into());
    }
    if root.digest == [0; 32] {
        return Err("binding: absent digest".into());
    }
    Ok(())
}

pub fn resident_check(roots: &[Summary; 3], scope: Scope) -> Result<(), String> {
    for (index, root) in roots.iter().enumerate() {
        if root.scope.object != scope.object {
            return Err(format!("resident: root {index} has a foreign object"));
        }
        if root.scope.generation != scope.generation {
            return Err(format!("resident: root {index} has a stale epoch"));
        }
        if root.start != 0 || root.len != BODY_BYTES as u32 {
            return Err(format!("resident: root {index} has the wrong range"));
        }
        if root.count > root.len.saturating_sub(2) || root.digest == [0; 32] {
            return Err(format!("resident: root {index} is not a checked summary"));
        }
    }
    if roots[0] != roots[1] || roots[1] != roots[2] {
        return Err("resident: the prebound roots disagree".into());
    }
    Ok(())
}

pub fn central_compare(issuer: &Summary, owners: &[Summary]) -> Result<(), String> {
    if owners.len() != 2 {
        return Err("central: both owners are required".into());
    }
    for owner in owners {
        issuer
            .require(owner)
            .map_err(|message| format!("central: {message}"))?;
    }
    Ok(())
}
