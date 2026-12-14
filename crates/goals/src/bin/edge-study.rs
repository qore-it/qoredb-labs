//! Compile the frozen historical windows and exercise physical projection reads.
#[path = "edge-study/access.rs"]
mod access;
#[path = "edge-study/controls.rs"]
mod controls;

use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    edge::{
        Files, VIEWS, bundle,
        family::{FAMILIES, Family},
        route,
    },
    edge_space::{self, Plan, Space},
};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SPEC: &[u8] = include_bytes!("../../../../docs/research/edge-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/edge-protocol.md");
const SLOTS: [usize; 5] = [4160, 4608, 5120, 6144, 8192];

fn plans(folder: &Path, create: bool) -> Result<Value> {
    if create {
        fs::create_dir(folder)?;
    }
    let mut rows = vec![];
    for family in FAMILIES {
        let views = Family::build(family)?.views;
        let space = Space::build(&views)?;
        let plan = Plan {
            schema: "qoredb-goals/edge-space/v1".into(),
            task: TaskKey::new("qoredb.multi-pb", "cold-edge-closure"),
            record_bytes: 4608,
            views,
        };
        let bytes = serde_json::to_vec(&plan)?;
        let path = folder.join(format!("{family}.json"));
        if create {
            fs::write(&path, &bytes)?;
        } else if fs::read(&path)? != bytes {
            return Err("changed page provenance".into());
        }
        let report = edge_space::search(&bytes)?;
        let slots = SLOTS.map(|width| {
            json!({"width":width,"best":space.best(width as u32),
            "first_fit":space.first_fit(width as u32)})
        });
        rows.push(json!({"family":family,"report":report,"slots":slots}));
    }
    if fs::read_dir(folder)?.count() != FAMILIES.len() {
        return Err("extra or missing plan".into());
    }
    Ok(
        json!({"schema":"qoredb-edge/covers/v1","plan_sha256":sha256_hex(SPEC),"protocol_sha256":sha256_hex(PROTOCOL),
        "qualification_evidence":false,"rows":rows}),
    )
}

struct Placement<'a> {
    family: &'a str,
    name: String,
    kind: &'static str,
    width: usize,
    masks: Vec<usize>,
    bytes: Files,
}

fn physical(data: &Path, root: &Path, create: bool) -> Result<Value> {
    let original = fs::read(data.join("covers.out"))?;
    let declared = plans(&data.join("plans"), false)?;
    if original != format!("{declared}\n").as_bytes() {
        return Err("changed cover proof".into());
    }
    if create {
        fs::create_dir(root)?;
    }
    let mut rows = vec![];
    for (family, proof) in FAMILIES
        .into_iter()
        .zip(declared["rows"].as_array().unwrap())
    {
        let f = Family::build(family)?;
        let independent = f.standalone();
        for (image, refdata) in [(false, &f), (true, &independent)] {
            for aligned in [false, true] {
                let kind = match (image, aligned) {
                    (false, false) => "Route",
                    (false, true) => "Aligned",
                    (true, false) => "ImageRoute",
                    (true, true) => "ImageAligned",
                };
                let p = Placement {
                    family,
                    name: format!("{family}-{kind}"),
                    kind,
                    width: 4160,
                    masks: vec![],
                    bytes: route::pack(refdata, aligned)?,
                };
                rows.push(access::case(root, &f, &p, create)?);
            }
            for (idx, width) in SLOTS.into_iter().enumerate() {
                if image && width == 4160 {
                    continue;
                }
                let candidate = &proof["slots"][idx]["best"];
                if !image && candidate.is_null() {
                    continue;
                }
                let masks = if image {
                    (0..VIEWS).map(|i| 1usize << i).collect::<Vec<_>>()
                } else {
                    serde_json::from_value(candidate["masks"].clone())?
                };
                let bytes = bundle::build(refdata, &masks, width)?;
                let name = if image {
                    format!("{family}-Image-{width}")
                } else {
                    format!("{family}-{width}")
                };
                let p = Placement {
                    family,
                    name,
                    kind: if image { "ImageBundle" } else { "Bundle" },
                    width,
                    masks,
                    bytes,
                };
                rows.push(access::case(root, &f, &p, create)?);
            }
        }
    }
    if fs::read_dir(root)?.count() != rows.len() {
        return Err("incomplete physical grid".into());
    }
    Ok(
        json!({"schema":"qoredb-edge/physical/v1","qualification_evidence":false,"plan_sha256":sha256_hex(SPEC),
        "protocol_sha256":sha256_hex(PROTOCOL),"covers_sha256":sha256_hex(&original),
        "controls":controls::run()?,"rows":rows}),
    )
}

fn main() -> Result<()> {
    let spec: Value = serde_json::from_slice(SPEC)?;
    if spec["families"] != json!(FAMILIES)
        || spec["slots"] != json!(SLOTS)
        || sha256_hex(SPEC) != "87ac250439ef1bd3e4ece6183bb579e4934361045b8dd1528f597a580ebaab2b"
    {
        return Err("changed Edge profile".into());
    }
    let args: Vec<_> = env::args().skip(1).collect();
    let report = match args.as_slice() {
        [cmd, folder] if cmd == "plans" => plans(Path::new(folder), true)?,
        [cmd, data, folder] if cmd == "build" => {
            physical(Path::new(data), Path::new(folder), true)?
        }
        [cmd, data, folder] if cmd == "verify" => {
            let rebuilt = physical(Path::new(data), Path::new(folder), false)?;
            let original = fs::read(Path::new(data).join("physical.out"))?;
            if original != format!("{rebuilt}\n").as_bytes() {
                return Err("physical transcript changed".into());
            }
            json!({"schema":"qoredb-edge/physical-verify/v1","ok":true,"sha256":sha256_hex(&original),
                "cases":rebuilt["rows"].as_array().unwrap().len(),"qualification_evidence":false})
        }
        _ => {
            return Err(
                "usage: edge-study plans FRESH | build DATA FRESH | verify DATA DIR".into(),
            );
        }
    };
    println!("{report}");
    Ok(())
}
