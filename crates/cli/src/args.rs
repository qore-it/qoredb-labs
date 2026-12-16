//! Minimal, strict argument parsing. No external parser is used so the operator
//! binary keeps a small dependency surface.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Failure, Result};

const SWITCHES: &[&str] = &[
    "help",
    "version",
    "envelope",
    "pretty",
    "continue-on-error",
    "cleanup",
    "start",
    "scan",
    "rebuild",
    "status",
    "time",
    "serial",
    "partitions",
    "tier",
    "tier-paused",
    "code-layout",
    "extent-layout",
    "reflink-repair",
    "share-proofs",
    "frame-index",
    "compact-frames",
    "no-trim",
];

pub struct Args {
    pub command: Option<String>,
    pub positional: Vec<String>,
    flags: BTreeMap<String, Option<String>>,
    help: bool,
}

impl Args {
    pub fn parse<I, S>(argv: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut args = Args {
            command: None,
            positional: Vec::new(),
            flags: BTreeMap::new(),
            help: false,
        };
        let mut tokens = argv.into_iter().map(Into::into);
        let mut literal = false;
        while let Some(token) = tokens.next() {
            if literal {
                args.positional.push(token);
                continue;
            }
            if token == "--" {
                literal = true;
                continue;
            }
            if let Some(rest) = token.strip_prefix("--") {
                if rest.is_empty() {
                    return Err(Failure::usage("empty long flag"));
                }
                let (name, inline) = match rest.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (rest, None),
                };
                if name.is_empty() {
                    return Err(Failure::usage("empty flag name"));
                }
                let is_switch = SWITCHES.contains(&name);
                if name == "help" {
                    args.help = true;
                    if inline.is_some() {
                        return Err(Failure::usage("--help takes no value"));
                    }
                    continue;
                }
                let value = match (inline, is_switch) {
                    (Some(value), _) => {
                        if is_switch {
                            return Err(Failure::usage(format!("--{name} takes no value")));
                        }
                        Some(value)
                    }
                    (None, true) => None,
                    (None, false) => match tokens.next() {
                        Some(value) if !value.starts_with("--") => Some(value),
                        _ => {
                            return Err(Failure::usage(format!("--{name} requires a value")));
                        }
                    },
                };
                if args.flags.insert(name.to_string(), value).is_some() {
                    return Err(Failure::usage(format!("--{name} was given more than once")));
                }
                continue;
            }
            if token.starts_with('-') && token.len() > 1 {
                if token == "-h" {
                    args.help = true;
                    continue;
                }
                return Err(Failure::usage(format!("unknown flag {token}")));
            }
            if args.command.is_none() {
                args.command = Some(token);
            } else {
                args.positional.push(token);
            }
        }
        Ok(args)
    }

    pub fn help_requested(&self) -> bool {
        self.help
    }

    pub fn has(&self, name: &str) -> bool {
        self.flags.contains_key(name)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.flags.get(name).and_then(|value| value.as_deref())
    }

    pub fn arg(&self, index: usize, label: &str) -> Result<&str> {
        self.positional
            .get(index)
            .map(String::as_str)
            .ok_or_else(|| Failure::usage(format!("missing {label} argument")))
    }

    pub fn optional_arg(&self, index: usize) -> Option<&str> {
        self.positional.get(index).map(String::as_str)
    }

    pub fn reject_unknown(&self, allowed: &[&str]) -> Result<()> {
        let allowed: BTreeSet<&str> = allowed.iter().copied().collect();
        for name in self.flags.keys() {
            if !allowed.contains(name.as_str()) {
                return Err(Failure::usage(format!("unknown flag --{name}")));
            }
        }
        Ok(())
    }

    pub fn reject_extra_positionals(&self, max: usize) -> Result<()> {
        if let Some(extra) = self.positional.get(max) {
            return Err(Failure::usage(format!("unexpected argument {extra}")));
        }
        Ok(())
    }

    pub fn optional_u64(&self, name: &str) -> Result<Option<u64>> {
        self.value(name)
            .map(|raw| parse_number(name, raw))
            .transpose()
    }

    pub fn optional_usize(&self, name: &str) -> Result<Option<usize>> {
        self.value(name)
            .map(|raw| parse_number(name, raw))
            .transpose()
    }

    /// Decimal digits only.
    pub fn strict_u64(&self, name: &str) -> Result<Option<u64>> {
        self.value(name)
            .map(|raw| parse_strict(name, raw))
            .transpose()
    }

    pub fn strict_usize(&self, name: &str) -> Result<Option<usize>> {
        self.value(name)
            .map(|raw| parse_strict(name, raw))
            .transpose()
    }
}
fn parse_number<T: std::str::FromStr>(name: &str, raw: &str) -> Result<T> {
    raw.parse::<T>()
        .map_err(|_| Failure::usage(format!("--{name}: invalid number {raw:?}")))
}

fn parse_strict<T: std::str::FromStr>(name: &str, raw: &str) -> Result<T> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Failure::usage(format!("--{name}: invalid number {raw:?}")));
    }
    parse_number(name, raw)
}
