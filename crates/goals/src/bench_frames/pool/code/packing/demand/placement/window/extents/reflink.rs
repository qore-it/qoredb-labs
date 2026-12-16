//! Match copy-on-write and conventional damage on one verified slot file.
use super::*;
mod observe;
mod site;

pub(super) use observe::compare;

const FIELDS: [&str; 6] = [
    "cloned_files",
    "cloned_bytes",
    "patched_pieces",
    "patched_bytes",
    "fallback_files",
    "fallback_bytes",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::bench_frames::pool::code::packing::demand::placement::window) enum Mode {
    Whole,
    Reflink,
}

impl Mode {
    pub(super) fn parse(value: Option<&String>) -> Result<Self> {
        match value.map(String::as_str) {
            None | Some("whole") => Ok(Self::Whole),
            Some("reflink") => Ok(Self::Reflink),
            Some(_) => Err(GoalError::Invalid(
                "--damage-repair must be whole or reflink".into(),
            )),
        }
    }

    pub(super) fn is_whole(&self) -> bool {
        *self == Self::Whole
    }
}

impl Serialize for Mode {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(if self.is_whole() { "whole" } else { "reflink" })
    }
}

/// The six counters the engine reports for an opt-in staged repair.
#[derive(Clone, Copy, Default, Eq, PartialEq, Serialize)]
pub(super) struct Reflink {
    cloned_files: u64,
    cloned_bytes: u64,
    patched_pieces: u64,
    patched_bytes: u64,
    fallback_files: u64,
    fallback_bytes: u64,
}

impl Reflink {
    pub(super) fn parse(value: &Value) -> Result<Self> {
        let map = value
            .as_object()
            .ok_or_else(|| GoalError::Invalid("reflink report must be an object".into()))?;
        ensure(
            map.len() == FIELDS.len() && FIELDS.iter().all(|key| map.contains_key(*key)),
            "reflink report must carry exactly six counters",
        )?;
        let field = |key: &str| {
            map.get(key)
                .and_then(Value::as_u64)
                .ok_or_else(|| GoalError::Invalid(format!("reflink.{key} is not a u64")))
        };
        Ok(Self {
            cloned_files: field("cloned_files")?,
            cloned_bytes: field("cloned_bytes")?,
            patched_pieces: field("patched_pieces")?,
            patched_bytes: field("patched_bytes")?,
            fallback_files: field("fallback_files")?,
            fallback_bytes: field("fallback_bytes")?,
        })
    }

    fn staged(bytes: u64, pieces: u64, patched: u64) -> Self {
        Self {
            cloned_files: 1,
            cloned_bytes: bytes,
            patched_pieces: pieces,
            patched_bytes: patched,
            fallback_files: 0,
            fallback_bytes: 0,
        }
    }

    fn fallback(bytes: u64) -> Self {
        Self {
            fallback_files: 1,
            fallback_bytes: bytes,
            ..Self::default()
        }
    }

    fn cloned(&self) -> bool {
        self.cloned_files == 1
    }
}

/// What this damage set is allowed to report.
#[derive(Clone, Copy)]
enum Expect {
    Staged {
        bytes: u64,
        pieces: u64,
        patched: u64,
    },
    Normal,
}

impl Expect {
    fn staged(bytes: u64, pieces: u64, total: u64, patched: u64) -> Result<Self> {
        ensure(
            pieces > 0 && pieces < total && patched >= pieces && patched < bytes,
            "damage set is not eligible for a staged clone",
        )?;
        Ok(Self::Staged {
            bytes,
            pieces,
            patched,
        })
    }

    fn accepts(&self, o: &Reflink) -> bool {
        match self {
            Self::Staged {
                bytes,
                pieces,
                patched,
            } => {
                *o == Reflink::staged(*bytes, *pieces, *patched) || *o == Reflink::fallback(*bytes)
            }
            Self::Normal => *o == Reflink::default(),
        }
    }

    fn row(&self) -> Value {
        match self {
            Self::Staged {
                bytes,
                pieces,
                patched,
            } => json!({"cloned_files":1,"cloned_bytes":bytes,"patched_pieces":pieces,
                "patched_bytes":patched,"fallback_files":0,"fallback_bytes":0}),
            Self::Normal => json!({"cloned_files":0,"cloned_bytes":0,"patched_pieces":0,
                "patched_bytes":0,"fallback_files":0,"fallback_bytes":0}),
        }
    }
}

/// The staged report may differ from the whole-file one in exactly one place.
fn verify(
    control: &Value,
    actual: &Value,
    expect: &Expect,
    slot: usize,
    observed: &Reflink,
) -> Result<()> {
    ensure(
        expect.accepts(observed),
        "staged repair reported an impossible outcome",
    )?;
    ensure(
        control.get("reflink").is_none()
            && control["members"]
                .as_array()
                .is_some_and(|rows| rows.len() == 8)
            && control["members"][slot]["written_bytes"].is_u64(),
        "invalid whole-file control",
    )?;
    let mut wanted = control.clone();
    wanted["reflink"] = json!(observed);
    if observed.cloned() {
        wanted["members"][slot]["written_bytes"] = json!(observed.patched_bytes);
    }
    ensure(
        actual == &wanted,
        "staged repair differs from verified page or charges",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_refuses_anything_but_whole_or_reflink() {
        assert!(Mode::parse(None).unwrap().is_whole());
        assert!(Mode::parse(Some(&"whole".into())).unwrap().is_whole());
        assert!(!Mode::parse(Some(&"reflink".into())).unwrap().is_whole());
        assert!(Mode::parse(Some(&"clone".into())).is_err());
        assert!(Mode::parse(Some(&String::new())).is_err());
    }

    #[test]
    fn counters_must_be_exactly_six_u64_fields() {
        let good = json!({"cloned_files":1,"cloned_bytes":45597,"patched_pieces":1,
            "patched_bytes":1523,"fallback_files":0,"fallback_bytes":0});
        assert_eq!(Reflink::parse(&good).unwrap().patched_bytes, 1_523);
        let mut extra = good.clone();
        extra["inode"] = json!(7);
        assert!(Reflink::parse(&extra).is_err());
        let mut short = good.clone();
        short.as_object_mut().unwrap().remove("fallback_bytes");
        assert!(Reflink::parse(&short).is_err());
        let mut negative = good.clone();
        negative["patched_bytes"] = json!(-1);
        assert!(Reflink::parse(&negative).is_err());
        let mut fractional = good.clone();
        fractional["cloned_bytes"] = json!(1.5);
        assert!(Reflink::parse(&fractional).is_err());
        assert!(Reflink::parse(&json!("reflink")).is_err());
    }

    #[test]
    fn eligibility_requires_some_but_not_every_piece() {
        assert!(Expect::staged(45597, 1, 4, 1523).is_ok());
        assert!(Expect::staged(45597, 3, 4, 8000).is_ok());
        assert!(Expect::staged(45597, 0, 4, 0).is_err());
        assert!(Expect::staged(45597, 4, 4, 45597).is_err());
        assert!(Expect::staged(45597, 1, 4, 45597).is_err());
        assert!(Expect::staged(45597, 1, 1, 1523).is_err());
        let staged = Expect::staged(45597, 2, 4, 3046).unwrap();
        assert!(staged.accepts(&Reflink::staged(45597, 2, 3046)));
        assert!(staged.accepts(&Reflink::fallback(45597)));
        assert!(!staged.accepts(&Reflink::default()));
        assert!(!staged.accepts(&Reflink::staged(45597, 1, 3046)));
        assert!(!staged.accepts(&Reflink::staged(45597, 2, 45597)));
        assert!(!Expect::Normal.accepts(&Reflink::staged(45597, 1, 1523)));
        assert!(Expect::Normal.accepts(&Reflink::default()));
        assert_eq!(Expect::Normal.row()["cloned_files"], json!(0));
        assert_eq!(staged.row()["patched_pieces"], json!(2));
    }
}
#[cfg(test)]
mod contract {
    use super::*;

    fn member(written: u64) -> Value {
        json!({"checked":32,"missing":0,"damaged":1,"created":0,"repaired":1,"read_bytes":0,
            "written_bytes":written,"readback_bytes":45597})
    }

    fn pair(members: Value, staged: &Reflink) -> (Value, Value) {
        let control = json!({"store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],"head":64,
            "external_through":64,"after":0,"through":32,"next":32,"group":null,"withhold":null,
            "scanned_ranges":32,"shard_bytes":45597,"source_read_bytes":0,"pair_checks":33,
            "pair_rejections":1,"members":members});
        let mut actual = control.clone();
        actual["reflink"] = serde_json::to_value(staged).unwrap();
        actual["members"][2]["written_bytes"] = json!(if staged.cloned() {
            staged.patched_bytes
        } else {
            45597
        });
        (control, actual)
    }

    fn members() -> Value {
        json!([
            member(0),
            member(0),
            member(45597),
            member(0),
            member(0),
            member(0),
            member(0),
            member(0)
        ])
    }

    #[test]
    fn a_staged_report_may_only_change_the_target_write_charge() {
        let staged = Reflink::staged(45597, 1, 1523);
        let (control, actual) = pair(members(), &staged);
        let expect = Expect::staged(45597, 1, 4, 1523).unwrap();
        verify(&control, &actual, &expect, 2, &staged).unwrap();

        let mut moved = actual.clone();
        moved["pair_rejections"] = json!(0);
        assert!(verify(&control, &moved, &expect, 2, &staged).is_err());

        let mut neighbour = actual.clone();
        neighbour["members"][1]["written_bytes"] = json!(45597);
        assert!(verify(&control, &neighbour, &expect, 2, &staged).is_err());

        let mut uncharged = actual.clone();
        uncharged["members"][2]["written_bytes"] = json!(45597);
        assert!(verify(&control, &uncharged, &expect, 2, &staged).is_err());

        let mut dropped = actual.clone();
        dropped.as_object_mut().unwrap().remove("reflink");
        assert!(verify(&control, &dropped, &expect, 2, &staged).is_err());

        let mut extra = actual.clone();
        extra["cloned"] = json!(true);
        assert!(verify(&control, &extra, &expect, 2, &staged).is_err());

        let mut readback = actual.clone();
        readback["members"][2]["readback_bytes"] = json!(1523);
        assert!(verify(&control, &readback, &expect, 2, &staged).is_err());
        for bad in [Value::Null, json!([]), json!([false]), json!("wrong")] {
            let mut changed = actual.clone();
            changed["members"] = bad;
            assert!(verify(&control, &changed, &expect, 2, &staged).is_err());
        }
        let mut unknown = actual.clone();
        unknown["members"][2]["moved"] = json!(0);
        assert!(verify(&control, &unknown, &expect, 2, &staged).is_err());
        assert!(verify(&Value::Null, &actual, &expect, 2, &staged).is_err());
    }

    #[test]
    fn a_whole_repair_may_not_claim_a_clone() {
        let zeros = Reflink::default();
        let (control, actual) = pair(members(), &zeros);
        verify(&control, &actual, &Expect::Normal, 2, &zeros).unwrap();

        let claimed = Reflink::staged(45597, 1, 1523);
        let (control, mut actual) = pair(members(), &zeros);
        actual["reflink"] = json!(claimed);
        actual["members"][2]["written_bytes"] = json!(1523);
        assert!(verify(&control, &actual, &Expect::Normal, 2, &claimed).is_err());

        let fallback = Reflink::fallback(45597);
        let (control, actual) = pair(members(), &fallback);
        let mut erased = actual.clone();
        erased["reflink"] = json!(zeros);
        assert!(
            verify(
                &control,
                &erased,
                &Expect::staged(45597, 1, 4, 1523).unwrap(),
                2,
                &fallback
            )
            .is_err()
        );
        verify(
            &control,
            &actual,
            &Expect::staged(45597, 1, 4, 1523).unwrap(),
            2,
            &fallback,
        )
        .unwrap();
        let mut wrong = actual.clone();
        wrong["members"][2]["written_bytes"] = json!(1523);
        assert!(
            verify(
                &control,
                &wrong,
                &Expect::staged(45597, 1, 4, 1523).unwrap(),
                2,
                &fallback
            )
            .is_err()
        );
    }
}
