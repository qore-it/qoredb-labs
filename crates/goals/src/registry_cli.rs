//! Read the Labs source registry and the production project's own history together.
use crate::{Cli, print_json, required};
use qoredb_goals::{
    GoalError,
    canonical::{is_sha256, sha256_hex},
    registry::{self, Event, Proposal},
};
use serde_json::json;
use std::{path::Path, process::ExitCode};

mod evidence;
mod source;

type Result<T> = std::result::Result<T, GoalError>;

pub(super) fn flags(command: &str) -> Option<&'static [&'static str]> {
    Some(match command {
        "project-status" => &["labs", "production"],
        "register-source" => &["registry", "repo", "revision", "name", "head"],
        "verify-source" => &["registry", "repo", "sha256"],
        "release-registry" => &["registry", "history", "since", "since-event"],
        "record-release" => &["registry", "history", "head", "event", "sha256", "evidence"],
        "release-plan" => &["plan"],
        "stage-release" => &[
            "registry",
            "source-sha256",
            "bin",
            "revision",
            "store",
            "performance",
            "out",
            "plan",
        ],
        "verify-release" => &[
            "bundle",
            "sha256",
            "drill",
            "evidence",
            "evidence-sha256",
            "bin",
            "registry",
        ],
        _ => return None,
    })
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode> {
    match cli.command.as_str() {
        "project-status" => return project_status(cli),
        "register-source" | "verify-source" => source_command(cli)?,
        "release-registry" => list(cli)?,
        "record-release" => record(cli)?,
        _ => return crate::release_cli::run(cli),
    }
    Ok(ExitCode::SUCCESS)
}

fn project_status(cli: &Cli) -> Result<ExitCode> {
    let view = registry::coordination::status(
        Path::new(required(cli, "labs")?),
        Path::new(required(cli, "production")?),
    )?;
    let ready = view["ready"] == true;
    print_json(&view)?;
    Ok(if ready {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn source_command(cli: &Cli) -> Result<()> {
    let registry = Path::new(required(cli, "registry")?);
    let repo = Path::new(required(cli, "repo")?);
    let register = cli.command == "register-source";
    let (pin, p) = if register {
        let head = required(cli, "head")?;
        let name = required(cli, "name")?.to_owned();
        let source = source::inspect(repo, required(cli, "revision")?)?;
        let proposal = Proposal { name, source };
        let pin = registry::register(registry, head, proposal.clone())?;
        (pin, proposal)
    } else {
        let pin = required(cli, "sha256")?;
        let proposal = registry::lookup(registry, pin)?;
        if source::inspect(repo, &proposal.source.revision)? != proposal.source {
            return Err(GoalError::Invalid(
                "source revision inventory or evidence differs".into(),
            ));
        }
        (pin.to_owned(), proposal)
    };
    if cli.json {
        print_json(
            &json!({"schema":"qoredb-labs/source-receipt/v1","source_sha256":pin,
            "proposal":p,"registered":register,"revision_verified":true,"checkout_verified":false,
            "binary_included":false,"deployment_authorized":false}),
        )
    } else {
        println!(
            "QoreDB Labs · {} {} at {}",
            if register { "registered" } else { "verified" },
            p.name,
            p.source.revision
        );
        println!("Source SHA-256: {pin}");
        println!("Committed source only. The working tree and production build were not verified.");
        Ok(())
    }
}

fn list(cli: &Cli) -> Result<()> {
    let flag = |k: &str| cli.flags.get(k).map(String::as_str);
    let view = registry::inspect(
        Path::new(required(cli, "registry")?),
        flag("history").map(Path::new),
        flag("since"),
        flag("since-event"),
    )?;
    if cli.json {
        return print_json(&json!({"schema":"qoredb-labs/registry-view/v1",
            "sources":view.sources,"events":view.events,"production":view.production,
            "deployment_authorized":false}));
    }
    println!(
        "QoreDB Labs · {} sources · head {}",
        view.sources.total, view.sources.head
    );
    for row in view.sources.entries {
        let p = row.item;
        println!(
            "  {} · {} · {} · {}",
            p.name, p.source.version, p.source.revision, row.sha256
        );
    }
    if let (Some(events), Some(state)) = (view.events, view.production) {
        println!(
            "QoreDB · {} · {} recorded events · head {}",
            state.installation.as_deref().unwrap_or("unassigned"),
            events.total,
            events.head
        );
        for row in events.entries {
            println!(
                "  {} · {} · {:?}",
                row.sequence, row.item.release, row.item.action
            );
        }
        println!(
            "Reported active: {}",
            state.active.as_deref().unwrap_or("offline")
        );
        for (id, release) in state.releases {
            println!(
                "  {id} ← {} · review {:?} · approval recorded: {} · rolled back: {}",
                release.source_name,
                release.review,
                release.approval_sha256.is_some(),
                release.rolled_back
            );
            for (case, pin) in release.open_regressions {
                println!("    open: {case} · {pin}");
            }
        }
    } else {
        println!("Production history not supplied; deployment status unknown.");
    }
    Ok(())
}

fn record(cli: &Cli) -> Result<()> {
    let pin = required(cli, "sha256")?;
    let path = Path::new(required(cli, "event")?);
    let raw = crate::release_cli::read_input(path, 64 << 10)?;
    if !is_sha256(pin) || sha256_hex(&raw) != pin {
        return Err(GoalError::Invalid("production event digest changed".into()));
    }
    let event: Event = serde_json::from_slice(&raw)?;
    if serde_json::from_slice::<serde_json::Value>(&raw)? != serde_json::to_value(&event)? {
        return Err(GoalError::Invalid(
            "unexpected production event fields".into(),
        ));
    }
    let evidence = crate::release_cli::read_input(Path::new(required(cli, "evidence")?), 4 << 20)?;
    if evidence.iter().all(u8::is_ascii_whitespace)
        || sha256_hex(&evidence) != event.evidence_sha256
    {
        return Err(GoalError::Invalid(
            "missing or mismatched production evidence".into(),
        ));
    }
    let sources = Path::new(required(cli, "registry")?);
    let history = Path::new(required(cli, "history")?);
    let previous = required(cli, "head")?;
    let binding = evidence::validate(&event, &evidence, sources, history, previous)?;
    let head = registry::record(sources, history, previous, event)?;
    if cli.json {
        print_json(
            &json!({"schema":"qoredb/production-receipt/v1","event_sha256":pin,
            "head":head,"evidence_check":binding,"record_only":true,"deployment_authorized":false}),
        )
    } else {
        println!("Recorded production metadata only · history head {head}");
        Ok(())
    }
}
