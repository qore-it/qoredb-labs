use crate::{Failure, Result, args::Args, commands, fail, output};
use qoredb::service::{Client, MAX_REQUEST, Request, Server, ServerOptions, VERSION};
use serde_json::json;
use std::io::{Read, Write};

fn path(args: &Args) -> Result<&str> {
    args.value("socket")
        .filter(|p| !p.is_empty())
        .ok_or_else(|| Failure::usage("--socket PATH is required"))
}

pub fn serve(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "socket",
        "max-clients",
        "idle-ms",
        "serial",
        "cache-bytes",
        "group-size",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let socket = path(args)?;
    let group_size = args.optional_usize("group-size")?.unwrap_or(1);
    if !(1..=8).contains(&group_size) {
        return Err(Failure::usage("--group-size must be 1..=8"));
    }
    let defaults = ServerOptions::default();
    let options = ServerOptions {
        max_clients: args
            .optional_usize("max-clients")?
            .unwrap_or(defaults.max_clients),
        idle_ms: args.optional_u64("idle-ms")?.unwrap_or(defaults.idle_ms),
        serial: args.has("serial"),
    };
    options
        .validate()
        .map_err(|e| Failure::usage(e.to_string()))?;
    let store = commands::open(root, args)?;
    let id = store.info().map_err(fail)?.store_id;
    let server = Server::bind_grouped(store, socket, options, group_size).map_err(fail)?;
    output::emit(
        out,
        &json!({"v":VERSION,"ready":true,"socket":socket,
        "store_id":id,"max_clients":options.max_clients,"idle_ms":options.idle_ms,"serial":options.serial,"group_size":group_size}),
    )?;
    out.flush().map_err(fail)?;
    server.run().map_err(fail)
}

pub fn request(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["socket", "pretty"])?;
    args.reject_extra_positionals(1)?;
    let socket = path(args)?;
    let input: Box<dyn Read> = match args.optional_arg(0) {
        None | Some("-") => Box::new(std::io::stdin()),
        Some(filename) => Box::new(std::fs::File::open(filename).map_err(fail)?),
    };
    let mut bytes = vec![];
    input
        .take(MAX_REQUEST as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() > MAX_REQUEST {
        return Err(Failure::usage("request exceeds 9 MiB"));
    }
    let request: Request =
        serde_json::from_slice(&bytes).map_err(|e| Failure::usage(e.to_string()))?;
    if matches!(request, Request::Begin { .. }) {
        return Err(Failure::usage("begin requires a persistent connection"));
    }
    let mut client = Client::connect(socket).map_err(fail)?;
    let answer = client.request(request).map_err(fail)?;
    if args.has("pretty") {
        output::emit_pretty(out, &answer)
    } else {
        output::emit(out, &answer)
    }
}

pub fn stop(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["socket"])?;
    args.reject_extra_positionals(0)?;
    let mut client = Client::connect(path(args)?).map_err(fail)?;
    client.shutdown().map_err(fail)?;
    output::emit(out, &json!({"shutdown_requested":true}))
}
