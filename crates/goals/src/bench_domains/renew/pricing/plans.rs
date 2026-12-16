//! The three renewal plans and the ordinary targeted control on one measured arm.
use super::Input;
use super::arithmetic::{Res, add, capacity, fraction, mul, rate, scale, sub};
use super::arm::Arm;

/// Full-page granularity of a cold bind.
pub(super) const PAGE: u64 = 4096;

pub(super) struct Plan {
    pub(super) sample: u64,
    pub(super) phase: u64,
    pub(super) shared: u64,
    pub(super) link_bytes: u64,
    pub(super) link: u64,
}

pub(super) struct Charges {
    /// The authenticated renewal bind: root record plus one open's route lookups.
    pub(super) bind: u64,
    /// Donor reads, target write, read-back and the original catalog.
    pub(super) body: u64,
    /// Every extent route record and every unit witness, walked once.
    pub(super) directory: u64,
    /// The control's own group repair on its media.
    pub(super) control_body: u64,
    /// The control's ordinary bind, with its marker and boundary-proof visits.
    pub(super) control_bind: u64,
    pub(super) repeated_header: u64,
    pub(super) retained: u64,
    pub(super) installation: u64,
    pub(super) return_phase: u64,
}

pub(super) struct PagePlan {
    pub(super) pages: u64,
    pub(super) bind: u64,
    pub(super) plan: Plan,
}

pub(super) struct Prices {
    pub(super) charges: Charges,
    pub(super) point_total: u64,
    pub(super) point_bps: u64,
    pub(super) foreground: u64,
    pub(super) normal: Plan,
    pub(super) verified: Plan,
    pub(super) terminal: Plan,
    pub(super) full: Plan,
    pub(super) ordinary: Plan,
    pub(super) normal_page: PagePlan,
    pub(super) verified_page: PagePlan,
    /// The shared budget left for the renewal phase after foreground and audit.
    pub(super) shared_phase_bps: u64,
    pub(super) shared_capacity: u64,
    pub(super) link_capacity: u64,
    pub(super) quarter_link_capacity: u64,
}

fn plan(arm: &Arm, foreground: u64, sample: u64, link_bytes: u64, handback: u64) -> Res<Plan> {
    let phase = rate(sample, arm.history, arm.logical, arm.repair_seconds)?;
    let shared = add(
        &[foreground, arm.repair.audit_replay, phase.max(handback)],
        "renewal shared rate",
    )?;
    let link = rate(link_bytes, arm.history, arm.logical, arm.repair_seconds)?;
    Ok(Plan {
        sample,
        phase,
        shared,
        link_bytes,
        link,
    })
}

pub(super) fn price(arm: &Arm, input: &Input) -> Res<Prices> {
    let body = arm.body()?;
    let bind = add(
        &[
            sub(
                arm.repair.cold_open,
                arm.repair.cold_record,
                "cold bind without the record walk",
            )?,
            input.root_bytes,
            input.cold_route_bytes,
        ],
        "authenticated bind",
    )?;
    let directory = add(&[input.route_bytes, input.witness_bytes], "directory")?;
    let retained = add(
        &[directory, input.root_bytes, input.table_keys_bytes],
        "installed metadata",
    )?;
    let installation = add(
        &[
            arm.repair.cold_open,
            input.install_read_bytes,
            arm.control.catalog,
            retained,
        ],
        "enrollment",
    )?;
    let complete = add(&[body, bind, input.route_bytes], "complete renewal")?;
    let returning = add(
        &[
            mul(arm.required, arm.group_bytes, "returned pieces")?,
            arm.control.catalog,
            bind,
            input.route_bytes,
        ],
        "bounded handback",
    )?;
    let return_phase = rate(
        returning,
        arm.history,
        arm.logical,
        arm.audit_seconds - arm.repair_seconds,
    )?;
    let repeated_header = add(
        &[57, mul(2, arm.control.route, "repeated marker")?],
        "repeated sweep header",
    )?;

    // A terminal recheck needs no second sweep of the original catalog.
    let verified = add(
        &[
            complete,
            bind,
            input.first_target_bytes,
            input.first_route_bytes,
            input.first_witness_bytes,
            if arm.restart.complete_first_page {
                0
            } else {
                repeated_header
            },
        ],
        "verified restart",
    )?;

    let full = add(
        &[
            complete,
            bind,
            repeated_header,
            arm.restart.extra_bytes,
            input.first_route_bytes,
        ],
        "full restart",
    )?;

    let control_body = arm.control_body()?;
    let control_bind = arm.control.cold;
    let ordinary = add(
        &[
            control_body,
            mul(2, control_bind, "ordinary binds")?,
            repeated_header,
            mul(2, input.control_target_bytes, "target and helper recheck")?,
            input.first_record_bytes,
        ],
        "ordinary targeted renewal",
    )?;

    let point_total = add(
        &[
            arm.point.shard,
            arm.point.proof,
            arm.point.visit,
            input.point_route_bytes,
        ],
        "sparse point volume",
    )?;
    let point_bps = scale(
        point_total,
        arm.point_rate,
        arm.logical,
        "sparse point rate",
    )?;
    let foreground = add(&[arm.movement, arm.scan, point_bps], "foreground rate")?;

    let normal = plan(arm, foreground, complete, arm.peak, return_phase)?;
    let verified_plan = plan(arm, foreground, verified, arm.peak, return_phase)?;
    let terminal = plan(
        arm,
        foreground,
        add(
            &[complete, bind, arm.group_bytes, directory],
            "terminal recheck",
        )?,
        arm.peak,
        return_phase,
    )?;
    let full_plan = plan(
        arm,
        foreground,
        full,
        add(&[arm.peak, input.first_peak_bytes], "restart link peak")?,
        return_phase,
    )?;
    let control_foreground = add(
        &[arm.movement, arm.scan, arm.control.point_bps],
        "ordinary foreground",
    )?;
    let ordinary_plan = plan(
        arm,
        control_foreground,
        ordinary,
        input.control_peak,
        arm.control.return_phase,
    )?;

    let pages = bind.div_ceil(PAGE);
    let bind_page = mul(pages, PAGE, "cold page floor")?;
    let normal_page = plan(
        arm,
        foreground,
        add(
            &[sub(complete, bind, "page bind")?, bind_page],
            "paged bind",
        )?,
        arm.peak,
        return_phase,
    )?;
    let verified_page = plan(
        arm,
        foreground,
        add(
            &[verified, mul(2, bind_page - bind, "two bind paddings")?],
            "paged verified bind",
        )?,
        arm.peak,
        return_phase,
    )?;

    let usable_shared = fraction(arm.shared_budget, 4, 5, "usable shared budget")?;
    let usable_link = fraction(arm.link_budget, 4, 5, "usable link budget")?;
    let quarter_link = fraction(arm.link_budget, 1, 5, "quarter link budget")?;
    let detached = add(
        &[foreground, arm.repair.audit_replay],
        "detached shared charges",
    )?;
    let shared_phase = usable_shared.saturating_sub(detached);

    Ok(Prices {
        charges: Charges {
            bind,
            body,
            directory,
            control_body,
            control_bind,
            repeated_header,
            retained,
            installation,
            return_phase,
        },
        point_total,
        point_bps,
        foreground,
        normal,
        verified: verified_plan,
        terminal,
        full: full_plan,
        ordinary: ordinary_plan,
        normal_page: PagePlan {
            pages,
            bind: bind_page,
            plan: normal_page,
        },
        verified_page: PagePlan {
            pages,
            bind: bind_page,
            plan: verified_page,
        },
        shared_phase_bps: shared_phase,
        shared_capacity: capacity(shared_phase, arm.history, arm.logical, arm.repair_seconds)?,
        link_capacity: capacity(usable_link, arm.history, arm.logical, arm.repair_seconds)?,
        quarter_link_capacity: capacity(
            quarter_link,
            arm.history,
            arm.logical,
            arm.repair_seconds,
        )?,
    })
}
