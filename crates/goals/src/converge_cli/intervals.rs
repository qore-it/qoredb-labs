use super::{Cli, GoalError, Value, required};
use crate::records::read_checked as read;
use qoredb_goals::tournament::protection::intervals;
use std::io::{BufReader, Read};

pub(super) fn run(cli: &Cli) -> Result<Value, GoalError> {
    let inv = required(cli, "inventory")?;
    let inv_pin = required(cli, "inventory-sha256")?;
    let trace = required(cli, "trace")?;
    let trace_pin = required(cli, "trace-sha256")?;
    read(inv, 65536, "interval", |file| {
        let mut bytes = Vec::new();
        file.take(65537).read_to_end(&mut bytes)?;
        read(trace, intervals::MAX_TRACE, "interval", |raw| {
            intervals::verify(&bytes, inv_pin, BufReader::new(raw), trace_pin)
        })
    })
}
