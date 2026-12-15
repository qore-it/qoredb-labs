//! Temporal range reads. Keep the original wire format without query flags.

use std::io::Write;

use qoredb::{BranchCut, RangeKind, RangeQuery, RangeSelector, Store};

use crate::args::Args;
use crate::branch;
use crate::commands::{open, page_limits, parse_selector, read_cut};
use crate::output;
use crate::{Failure, Result, fail};

const ENHANCED_FLAGS: &[&str] = &[
    "selector", "changes", "from", "to", "prefix", "kind", "contains", "cursor",
];

pub fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    if ENHANCED_FLAGS.iter().any(|flag| args.has(flag)) {
        enhanced(args, out)
    } else {
        crate::reads::range(args, out, err)
    }
}

fn enhanced(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "branch",
        "cut",
        "at",
        "after",
        "rows",
        "bytes",
        "examined",
        "cache-bytes",
        "pretty",
        "envelope",
        "selector",
        "changes",
        "from",
        "to",
        "prefix",
        "kind",
        "contains",
        "cursor",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    if args.has("after") {
        return Err(Failure::usage(
            "--after is not supported by enhanced range; resume with --cursor",
        ));
    }
    if args.value("cursor").is_some_and(str::is_empty) {
        return Err(Failure::usage("--cursor must not be empty"));
    }
    let root = args.arg(0, "ROOT")?;
    let query = query(args)?;
    let limits = page_limits(args)?;
    let named = branch::selected(args)?;
    let store = open(root, args)?;
    let cut = cut(&store, args, named)?;
    let page = store
        .query_range(&cut, &query, args.value("cursor"), limits)
        .map_err(fail)?;
    let value = output::to_value(&page)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

/// Enhanced mode always reads one `BranchCut`, including main.
fn cut(store: &Store, args: &Args, named: Option<&str>) -> Result<BranchCut> {
    let name = named.unwrap_or("main");
    let anchored = args.value("cut").is_some() || args.value("at").is_some();
    if let (Some(token), false) = (args.value("cursor"), anchored) {
        let sequence = qoredb::range_cursor_sequence(token).map_err(fail)?;
        return store.branch_pin(name, Some(sequence)).map_err(fail);
    }
    if named.is_some() {
        return branch::read_branch_cut(store, args, name);
    }
    let cut = read_cut(store, args)?;
    let info = store.info().map_err(fail)?;
    if cut.store_id != info.store_id {
        return Err(Failure::new("cut store_id does not match this store"));
    }
    store.branch_pin("main", Some(cut.sequence)).map_err(fail)
}

fn query(args: &Args) -> Result<RangeQuery> {
    if args.has("selector") && args.has("changes") {
        return Err(Failure::usage(
            "--selector and --changes are mutually exclusive",
        ));
    }
    let selector = match (args.value("changes"), args.value("selector")) {
        (Some(raw), _) => parse_changes(raw)?,
        (_, Some("all")) => RangeSelector::All,
        (_, Some(raw)) => RangeSelector::One(parse_selector(raw)?),
        _ => RangeSelector::default(),
    };
    let query = RangeQuery {
        selector,
        start: args.value("from").map(str::to_owned),
        end: args.value("to").map(str::to_owned),
        prefix: args.value("prefix").map(str::to_owned),
        contains: args.value("contains").map(str::to_owned),
        kind: args.value("kind").map(parse_kind).transpose()?,
    };
    query
        .validate()
        .map_err(|e| Failure::usage(e.to_string()))?;
    Ok(query)
}

fn parse_changes(raw: &str) -> Result<RangeSelector> {
    let raw = raw.strip_prefix("changes:").unwrap_or(raw);
    if let Some(rest) = raw.strip_prefix("recorded:") {
        let (start, end) = pair::<u64>(rest, "recorded")?;
        return Ok(RangeSelector::RecordedChanges { start, end });
    }
    if let Some(rest) = raw
        .strip_prefix("event-time:")
        .or_else(|| raw.strip_prefix("event_time:"))
    {
        let (start, end) = pair::<i64>(rest, "event-time")?;
        return Ok(RangeSelector::EventChanges { start, end });
    }
    Err(Failure::usage(format!(
        "unknown changes range {raw:?}; use recorded:START:END or event-time:START:END"
    )))
}

fn pair<T: std::str::FromStr>(rest: &str, label: &str) -> Result<(T, T)> {
    let (start, end) = rest
        .split_once(':')
        .ok_or_else(|| Failure::usage(format!("changes {label} expects START:END")))?;
    let parse = |part: &str, bound: &str| {
        part.parse::<T>()
            .map_err(|_| Failure::usage(format!("changes {label}: invalid {bound}")))
    };
    Ok((parse(start, "start")?, parse(end, "end")?))
}

fn parse_kind(raw: &str) -> Result<RangeKind> {
    match raw {
        "live" => Ok(RangeKind::Live),
        "any" => Ok(RangeKind::Any),
        "put" => Ok(RangeKind::Put),
        "restore" => Ok(RangeKind::Restore),
        "delete" => Ok(RangeKind::Delete),
        other => Err(Failure::usage(format!(
            "unknown range kind {other:?}; use live, any, put, restore or delete"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qoredb::{MAX_ID_BYTES, Selector, VersionId};

    fn args(argv: &[&str]) -> Args {
        Args::parse(argv.iter().copied()).unwrap()
    }

    fn selection(raw: &str) -> Result<RangeSelector> {
        query(&args(&["range", "root", "--selector", raw])).map(|q| q.selector)
    }

    #[test]
    fn parses_every_selector_form() {
        assert!(matches!(
            selection("latest").unwrap(),
            RangeSelector::One(Selector::Latest)
        ));
        assert!(matches!(
            selection("oldest").unwrap(),
            RangeSelector::One(Selector::Oldest)
        ));
        assert!(matches!(selection("all").unwrap(), RangeSelector::All));
        assert!(matches!(
            selection("exact:7:3").unwrap(),
            RangeSelector::One(Selector::Exact(VersionId {
                transaction: 7,
                ordinal: 3
            }))
        ));
        assert!(matches!(
            selection("event-time:-5").unwrap(),
            RangeSelector::One(Selector::EventTime(-5))
        ));
        assert!(matches!(
            selection("event_time:-5").unwrap(),
            RangeSelector::One(Selector::EventTime(-5))
        ));
        assert!(selection("exact:1:255").is_ok());
        assert!(selection("exact:0:0").is_err());
        assert!(selection("exact:1:256").is_err());
    }

    #[test]
    fn refuses_malformed_selectors() {
        for raw in [
            "",
            "newest",
            "all:1",
            "exact:1",
            "exact:x:1",
            "event-time:x",
        ] {
            assert!(selection(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn parses_half_open_changes_ranges() {
        let RangeSelector::RecordedChanges { start, end } = parse_changes("recorded:1:4").unwrap()
        else {
            panic!("expected recorded changes");
        };
        assert_eq!((start, end), (1, 4));
        let RangeSelector::RecordedChanges { start, end } =
            parse_changes("changes:recorded:1:4").unwrap()
        else {
            panic!("expected recorded changes");
        };
        assert_eq!((start, end), (1, 4));
        let RangeSelector::EventChanges { start, end } = parse_changes("event-time:-3:5").unwrap()
        else {
            panic!("expected event changes");
        };
        assert_eq!((start, end), (-3, 5));
    }

    #[test]
    fn refuses_invalid_changes_ranges() {
        for raw in [
            "",
            "recorded:0:4",
            "recorded:4:4",
            "recorded:5:4",
            "recorded:1",
            "recorded:x:4",
            "event-time:5:5",
            "event-time:5:4",
            "event-time:1",
            "utc:1:2",
        ] {
            assert!(
                query(&args(&["range", "root", "--changes", raw])).is_err(),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn only_explicit_kind_overrides_the_engine() {
        assert!(
            query(&args(&["range", "root", "--prefix", "a"]))
                .unwrap()
                .kind
                .is_none()
        );
        assert!(matches!(parse_kind("restore").unwrap(), RangeKind::Restore));
        assert!(parse_kind("tombstone").is_err());
    }

    #[test]
    fn rejects_conflicting_or_empty_bounds() {
        assert!(query(&args(&["range", "root", "--prefix", "a", "--from", "a"])).is_err());
        assert!(query(&args(&["range", "root", "--prefix", "a", "--to", "b"])).is_err());
        assert!(
            query(&args(&[
                "range",
                "root",
                "--selector",
                "all",
                "--changes",
                "recorded:1:2"
            ]))
            .is_err()
        );
        assert!(query(&args(&["range", "root", "--from", "b", "--to", "b"])).is_err());
        assert!(query(&args(&["range", "root", "--from", "c", "--to", "b"])).is_err());
        assert!(query(&args(&["range", "root", "--from", ""])).is_err());
        assert!(query(&args(&["range", "root", "--contains", ""])).is_err());
        let long = "x".repeat(4097);
        assert!(query(&args(&["range", "root", "--contains", long.as_str()])).is_err());
        let key = "k".repeat(MAX_ID_BYTES + 1);
        assert!(query(&args(&["range", "root", "--from", key.as_str()])).is_err());
        assert!(query(&args(&["range", "root", "--prefix", key.as_str()])).is_err());
    }

    #[test]
    fn builds_the_documented_default_query() {
        let built = query(&args(&["range", "root"])).unwrap();
        assert!(matches!(
            built.selector,
            RangeSelector::One(Selector::Latest)
        ));
        assert!(built.kind.is_none());
        assert!(built.start.is_none() && built.end.is_none() && built.prefix.is_none());

        let built = query(&args(&["range", "root", "--selector", "all"])).unwrap();
        assert!(matches!(built.selector, RangeSelector::All));
        assert!(built.kind.is_none());

        let built = query(&args(&[
            "range",
            "root",
            "--changes",
            "recorded:2:9",
            "--kind",
            "delete",
        ]))
        .unwrap();
        let RangeSelector::RecordedChanges { start, end } = built.selector else {
            panic!("expected recorded changes");
        };
        assert_eq!((start, end), (2, 9));
        assert!(matches!(built.kind, Some(RangeKind::Delete)));
    }
}
