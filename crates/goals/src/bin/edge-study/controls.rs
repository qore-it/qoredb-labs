use super::Result;
use qoredb_goals::edge::{self, ENTRY, Grant, bundle, family::Family, route};

pub(super) fn run() -> Result<Vec<String>> {
    let mut checks = vec![];
    let mut reject = |name: &str, success: bool| -> Result<()> {
        if success {
            return Err(format!("unsafe release: {name}").into());
        }
        checks.push(name.to_owned());
        Ok(())
    };
    let f = Family::build("One")?;
    let g = f.grant(1);
    for bundle_mode in [false, true] {
        let (files, width, label) = if bundle_mode {
            (bundle::build(&f, &[511], 4608)?, 4608, "bundle")
        } else {
            (route::build(&f)?, 4160, "route")
        };
        let entry = &files.catalog[ENTRY..2 * ENTRY];
        let (off, len) = edge::locate(g, entry, bundle_mode)?;
        let ticket = &files.directory[off..off + len];
        let a = edge::address(bundle_mode, g, entry, ticket, 1)?;
        let data = &files.records[a.index * width..(a.index + 1) * width];
        let check = |grant, t: &[u8], d: &[u8], p| edge::answer(bundle_mode, grant, entry, t, p, d);
        if check(g, ticket, data, 1)? != f.page(1, 1) {
            return Err("invalid good control".into());
        }
        for (name, altered) in [
            ("revoked", Grant { revoked: true, ..g }),
            ("tenant", Grant { tenant: 2, ..g }),
            ("object", Grant { object: 0, ..g }),
            ("branch", Grant { branch: 2, ..g }),
            ("cohort", Grant { cohort: 4, ..g }),
            ("generation", Grant { generation: 1, ..g }),
            ("epoch", Grant { epoch: 0, ..g }),
            ("version", Grant { version: 0, ..g }),
            ("order", Grant { order: 2, ..g }),
        ] {
            reject(
                &format!("{label}_{name}"),
                check(altered, ticket, data, 1).is_ok(),
            )?;
        }
        let mut altered = ticket.to_vec();
        altered[32] ^= 1;
        reject(
            &format!("{label}_locator"),
            check(g, &altered, data, 1).is_ok(),
        )?;
        reject(
            &format!("{label}_wrong_page"),
            check(g, ticket, data, 2).is_ok(),
        )?;
        reject(
            &format!("{label}_missing"),
            check(g, ticket, &[], 1).is_ok(),
        )?;
        reject(
            &format!("{label}_truncated"),
            check(g, ticket, &data[..width - 1], 1).is_ok(),
        )?;
        let mut corrupt = data.to_vec();
        corrupt[210] ^= 1;
        let guard = edge::guard(a.index, &corrupt[64..]);
        corrupt[..64].copy_from_slice(&guard);
        reject(
            &format!("{label}_rehashed"),
            check(g, ticket, &corrupt, 1).is_ok(),
        )?;
    }
    let mut bad = Family::build("One")?;
    bad.bodies[1][4096..8192].fill(0);
    let invalid = bundle::build(&bad, &[511], 4608)?;
    reject(
        "rehashed_negative",
        edge::recover_one(
            &invalid.records[4672..9216],
            &invalid.directory,
            &invalid.catalog,
            1,
            1,
            false,
        )
        .is_ok(),
    )?;
    let private = Family::build("Private")?;
    reject(
        "cohort_bypass",
        bundle::build(&private, &[511], 8192).is_ok(),
    )?;
    reject("missing_member", bundle::build(&f, &[255], 4608).is_ok())?;
    reject(
        "repeated_member",
        bundle::build(&f, &[511, 1], 4608).is_ok(),
    )?;
    let mut wrong = Family::build("One")?;
    wrong.views[1].windows[1][0].start += 1;
    wrong.bodies[1][4096..8192].copy_from_slice(f.page(0, 1));
    let substituted = bundle::build(&wrong, &[511], 4608)?;
    let exposed = edge::recover_one(
        &substituted.records[4672..9216],
        &substituted.directory,
        &substituted.catalog,
        1,
        1,
        false,
    )?;
    reject("valid_but_wrong_prior", exposed == f.page(1, 1))?;
    reject(
        "wrong_root_at_current_cut",
        edge::recover_one(
            &substituted.records[4672..9216],
            &substituted.directory,
            &bundle::build(&f, &[511], 4608)?.catalog,
            1,
            1,
            false,
        )
        .is_ok(),
    )?;
    if edge::count(f.page(1, 1)) == 0
        || edge::count(f.page(1, 2)) != 0
        || &f.page(1, 1)[..3] != b"aba"
    {
        return Err("unexercised negative or seam".into());
    }
    Ok(checks)
}
