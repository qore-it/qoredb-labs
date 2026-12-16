//! Each arm starts with the same fault and must independently restore the inventory.
use super::super::*;
use super::site::{Case, Extent, Page, Span, apply, expected, pages, reread, restored, target};
use super::{Expect, Reflink, verify};
use std::fs::File;

const REPS: usize = 4;

fn median(values: &[u64]) -> u64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[(REPS - 1) / 2].midpoint(sorted[REPS / 2])
}

struct Job<'a> {
    trial: &'a Trial<'a>,
    file: &'a Extent,
    page: Page,
    limit: usize,
    before: Vec<u8>,
}

impl Job<'_> {
    fn invoke(&self, page: Page, staged: bool) -> Result<(Value, u64)> {
        let limit = self.limit.to_string();
        let after = page.after.to_string();
        let mut args = vec![
            self.trial.catalog,
            Path::new("--tier-code"),
            self.trial.pool,
            Path::new("--ranges"),
            Path::new(&limit),
            Path::new("--after"),
            Path::new(&after),
        ];
        if staged {
            args.push(Path::new("--reflink-repair"));
        }
        let start = Instant::now();
        let report = self.trial.case.cli("repair-code", &args)?;
        Ok((report, micros(start)))
    }

    fn run(&self, case: Case, spans: &[Span], staged: bool) -> Result<(Value, u64, Value)> {
        let path = &self.file.path;
        let mut old = File::open(path)?;
        apply(case, path, spans)?;
        let damaged = reread(&mut old)?;
        ensure(
            case == Case::Missing || damaged != self.before,
            "fault did not change the file",
        )?;
        ensure(
            measure::unchanged(self.trial).is_err(),
            "inventory accepted damage",
        )?;
        let (reply, elapsed) = self.invoke(self.page, staged)?;
        let prev = old.metadata()?;
        let installed = path.metadata()?;
        ensure(
            prev.dev() == installed.dev()
                && prev.ino() != installed.ino()
                && prev.nlink() == 0
                && installed.nlink() == 1
                && reread(&mut old)? == damaged,
            "repair changed the retained descriptor or did not replace its inode",
        )?;
        restored(self.trial, self.file, &self.before)?;
        let evidence = json!({
            "old":prev.ino(),"new":installed.ino(),"replaced":true,"old_bytes_preserved":true,
            "old_bytes":prev.len(),"old_allocated_bytes":prev.blocks()*512,
            "new_allocated_bytes":installed.blocks()*512,
        });
        Ok((reply, elapsed, evidence))
    }

    fn paired(&self, case: Case, spans: &[Span], expect: Expect, reverse: bool) -> Result<Value> {
        let control = expected(self.trial, self.page, self.file, case, spans)?;
        let mut observed = None;
        let mut control_us = Vec::new();
        let mut staged_us = Vec::new();
        let mut descriptors = Vec::new();
        for round in 0..REPS {
            let first = reverse ^ (round % 2 == 1);
            for staged in [first, !first] {
                let (reply, elapsed, inode) = self.run(case, spans, staged)?;
                if staged {
                    let parsed = Reflink::parse(&reply["reflink"])?;
                    verify(&control, &reply, &expect, self.file.slot, &parsed)?;
                    ensure(
                        observed.is_none_or(|o| o == parsed),
                        "reflink counters changed between repetitions",
                    )?;
                    observed = Some(parsed);
                    staged_us.push(elapsed);
                } else {
                    ensure(
                        reply == control,
                        "whole-file page differs from independent charges",
                    )?;
                    control_us.push(elapsed);
                }
                descriptors.push(json!({"staged":staged,"inode":inode}));
            }
        }
        let staged = observed.expect("nonempty staged series");
        let whole = self.file.bytes;
        let old = if case == Case::WrongLength {
            whole - 1
        } else {
            whole
        };
        let marginal = if staged.cloned() {
            let intervals = spans.iter().map(|s| (s.offset, s.len)).collect::<Vec<_>>();
            staging::dirty(&intervals, staging::BLOCK)?
        } else {
            staging::block(whole)
        };
        let label = if case == Case::Eligible && self.file.spans.len() == 1 {
            "singleton"
        } else {
            case.name()
        };
        Ok(
            json!({"case":label,"exercised":true,"pieces_in_file":self.file.spans.len(),
            "damaged_pieces":spans.len(),"damaged_bytes":spans.iter().map(|s|s.len).sum::<u64>(),
            "expected":expect.row(),"observed":staged,"control":control,
            "path":if staged.cloned(){"clone"}else if staged.fallback_files==1{"fallback"}else{"whole"},
            "reps":REPS,"control_us":control_us,"staged_us":staged_us,
            "median_control_us":median(&control_us),"median_staged_us":median(&staged_us),
            "write_4k":{"whole":staging::block(whole),"staged":marginal},
            "readback_bytes":{"whole":whole,"staged":whole},
            "coexistence":staging::coexist(old,whole,marginal),
            "descriptors":descriptors,"verified":true}),
        )
    }

    fn unexamined(&self, other: Page, spans: &[Span]) -> Result<Value> {
        apply(Case::Unexamined, &self.file.path, spans)?;
        let damaged = fs::read(&self.file.path)?;
        let id = self.file.path.metadata()?.ino();
        let oracle = expected(self.trial, other, self.file, Case::Unexamined, spans)?;
        for staged in [false, true] {
            let (reply, _) = self.invoke(other, staged)?;
            if staged {
                verify(
                    &oracle,
                    &reply,
                    &Expect::Normal,
                    self.file.slot,
                    &Reflink::default(),
                )?;
            } else {
                ensure(reply == oracle, "wrong control page for unexamined damage")?;
            }
            ensure(
                fs::read(&self.file.path)? == damaged && self.file.path.metadata()?.ino() == id,
                "repair modified a file outside its page",
            )?;
        }
        let (fix, _) = self.invoke(self.page, false)?;
        ensure(
            fix == expected(self.trial, self.page, self.file, Case::Eligible, spans)?,
            "unexamined fault changed during recovery",
        )?;
        restored(self.trial, self.file, &self.before)?;
        Ok(
            json!({"case":"unexamined","exercised":true,"scanned_after":other.after,
            "scanned_ranges":other.end-other.start,"damage_preserved":true,"observed":Reflink::default(),
            "path":"unexamined","verified":true}),
        )
    }
}

pub(in super::super) fn compare(
    t: &Trial<'_>,
    page: usize,
    victim: damage::Victim,
    individual: &Value,
    grouped: &Value,
    reverse: bool,
) -> Result<(Value, staging::Writes)> {
    measure::unchanged(t)?;
    let file = target(t, victim.extent, victim.slot)?;
    let pages = pages(t, page)?;
    let home = pages
        .iter()
        .find(|p| (p.start..p.end).contains(&victim.index))
        .ok_or_else(|| GoalError::Invalid("victim outside every page".into()))?;
    let elsewhere = pages
        .iter()
        .find(|p| p.start != home.start)
        .copied()
        .unwrap_or(Page {
            start: t.items.len(),
            end: t.items.len(),
            after: t.inv.transactions,
        });
    let job = Job {
        trial: t,
        file: &file,
        page: *home,
        limit: page,
        before: fs::read(&file.path)?,
    };
    let patch = file
        .spans
        .iter()
        .position(|s| s.index == victim.index)
        .ok_or_else(|| GoalError::Invalid("victim not in selected slot".into()))?;
    let piece = file.spans[patch];
    ensure(
        individual["written_bytes"] == piece.len
            && grouped["written_bytes"] == file.bytes
            && grouped["offset"] == piece.offset
            && file.bytes == job.before.len() as u64
            && grouped["repair"] == expected(t, *home, &file, Case::Eligible, &[piece])?,
        "original damage controls disagree with the staged target",
    )?;
    let mut rows = Vec::new();
    let mut writes = staging::credit(file.bytes, piece.len, None);
    for case in Case::ALL {
        let spans = match case {
            Case::Eligible => vec![piece],
            Case::Multi if file.spans.len() >= 3 => {
                vec![piece, file.spans[usize::from(patch == 0)]]
            }
            Case::Multi => {
                rows.push(
                    json!({"case":"multi","exercised":false,"reason":"fewer than three pieces"}),
                );
                continue;
            }
            Case::Unexamined => {
                rows.push(job.unexamined(elsewhere, &[piece])?);
                continue;
            }
            Case::AllBad if file.spans.len() == 1 => continue,
            Case::AllBad | Case::WrongLength | Case::Missing => file.spans.clone(),
        };
        let total = file.spans.len() as u64;
        let count = spans.len() as u64;
        let patched = spans.iter().map(|s| s.len).sum::<u64>();
        let expect = if count < total {
            Expect::staged(file.bytes, count, total, patched)?
        } else {
            Expect::Normal
        };
        let row = job.paired(case, &spans, expect, reverse)?;
        if case == Case::Eligible && row["path"] == "clone" {
            let dirty = staging::dirty(&[(piece.offset, piece.len)], staging::BLOCK)?;
            writes = staging::credit(file.bytes, piece.len, Some((piece.len, dirty)));
        }
        rows.push(row);
    }
    Ok((
        json!({"mode":"reflink","target":{"extent":file.extent,"slot":file.slot,
        "file":file.name,"file_bytes":file.bytes,"pieces":file.spans.len(),
        "piece_bytes":piece.len,"offset":piece.offset},"whole_file_bytes":file.bytes,
        "individual_piece_bytes":piece.len,"cases":rows,"writes":writes.row(),
        "assumptions":"paired offline commands, alternating first arm; held damaged descriptor (original before unlink for missing); per-inode st_blocks can include shared blocks; no device or service credit",
        "qualification":"none"}),
        writes,
    ))
}
