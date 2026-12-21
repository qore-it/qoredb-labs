use super::{GoalError, Source};
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Deserialize)]
struct Root {
    workspace: Workspace,
}

#[derive(Deserialize)]
struct Workspace {
    members: Vec<String>,
    package: Defaults,
}

#[derive(Deserialize)]
struct Defaults {
    version: String,
}

#[derive(Deserialize)]
struct Crate {
    package: Package,
    #[serde(default)]
    bin: Vec<Binary>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    version: Inherited,
}

#[derive(Deserialize)]
struct Inherited {
    workspace: bool,
}

#[derive(Deserialize)]
struct Binary {
    name: String,
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, GoalError> {
    toml::from_str(text)
        .map_err(|_| GoalError::Invalid("invalid or incomplete source Cargo.toml".into()))
}

pub(super) fn parse_workspace_manifest(manifest: &str) -> Result<String, GoalError> {
    let Root { workspace } = parse(manifest)?;
    for required in ["crates/cli", "crates/engine"] {
        if !workspace.members.iter().any(|member| member == required) {
            return Err(GoalError::Invalid(format!(
                "missing workspace member: {required}"
            )));
        }
    }
    Source::validate_version(&workspace.package.version)?;
    Ok(workspace.package.version)
}

pub(super) fn certifies_cli(manifest: &str) -> Result<(), GoalError> {
    let cli: Crate = parse(manifest)?;
    if cli.package.name != "qoredb-cli"
        || !cli.package.version.workspace
        || cli.bin.iter().filter(|bin| bin.name == "qoredb").count() != 1
    {
        return Err(GoalError::Invalid(
            "expected the workspace qoredb-cli package and qoredb binary".into(),
        ));
    }
    Ok(())
}

pub(super) fn certifies_engine(manifest: &str) -> Result<(), GoalError> {
    let engine: Crate = parse(manifest)?;
    if engine.package.name != "qoredb" || !engine.package.version.workspace {
        return Err(GoalError::Invalid(
            "expected the workspace qoredb engine package".into(),
        ));
    }
    Ok(())
}
