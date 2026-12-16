use super::super::extent::grouping::inspect;
use super::{
    Capability, Control, Fixture, Result, Run, WIDTH, admission::Admission, copy_dir, copy_run,
    ensure, tools,
};
use crate::check_store::{
    extent::Sheet,
    reflink::{Kind, Shape, offline},
    tier_code::Repair,
};
use std::{fs, io::Read, os::unix::fs::MetadataExt};

pub(super) struct Offline {
    pub single: Shape,
    pub multiple: Shape,
    pub wrong_length: Shape,
    pub all_damaged: Shape,
    pub missing: Shape,
    pub withheld: Shape,
    pub pages: u64,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    capability: Capability,
    source: &Admission,
) -> Result<Offline> {
    let sheet = Sheet::derive(&control.objects, WIDTH)?;
    let mut pages = 0;
    let mut test = |name: &str, kind: Kind, n: u64| -> Result<Shape> {
        let root = copy_run(run, &source.root, &format!("reflink-{name}-store"))?;
        let dir = copy_dir(run, &source.dir, &format!("reflink-{name}"))?;
        let want = offline(f.store, &control.objects, &sheet, capability, kind, n)?;
        let extent = want.extent as usize;
        let path = tools::mapped(f, control, &sheet, &dir, extent, want.slot)?;
        let original = fs::read(&path)?;
        let mut old = fs::File::open(&path)?;
        let mut damaged = original.clone();
        if kind == Kind::Missing {
            fs::remove_file(&path)?;
        } else {
            if kind == Kind::WrongLength {
                damaged.pop();
            } else {
                tools::corrupt(
                    &mut damaged,
                    control,
                    &sheet,
                    extent,
                    want.slot,
                    &want.damaged,
                )?;
            }
            ensure(original != damaged, "the damage did not change the target")?;
            fs::write(&path, &damaged)?;
        }
        let raw = run
            .cmd(vec![
                "repair-code".into(),
                root,
                "--tier-code".into(),
                dir.clone(),
                "--group".into(),
                want.page.group.expect("target group").to_string(),
                "--withhold".into(),
                want.page.withhold.expect("withheld group").to_string(),
                "--reflink-repair".into(),
            ])?
            .0;
        let (page, reflink) = Repair::parse_reflink(raw)?;
        ensure(
            page == want.page && reflink == want.reflink,
            &format!("wrong {name} page or charges: {page:?} {reflink:?}"),
        )?;
        let mut retained = Vec::new();
        old.read_to_end(&mut retained)?;
        let same = old.metadata()?.ino() == fs::metadata(&path)?.ino();
        ensure(
            retained == damaged && same == (kind == Kind::Unexamined),
            "repair mutated the old inode or touched a withheld file",
        )?;
        if kind == Kind::Unexamined {
            ensure(fs::read(&path)? == damaged, "withheld damage changed")?;
            fs::write(&path, &original)?;
        }
        inspect(f, control, &sheet, &dir)?;
        pages += 1;
        Ok(Shape {
            page,
            reflink,
            ..want
        })
    };
    Ok(Offline {
        single: test("single", Kind::Eligible, 1)?,
        multiple: test("multiple", Kind::Eligible, 2)?,
        wrong_length: test("short", Kind::WrongLength, 0)?,
        all_damaged: test("damaged", Kind::AllDamaged, 0)?,
        missing: test("missing", Kind::Missing, 0)?,
        withheld: test("withheld", Kind::Unexamined, 1)?,
        pages,
    })
}
