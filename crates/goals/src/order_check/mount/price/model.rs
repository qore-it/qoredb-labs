//! Per-archive rates, cold inventories, and storage accounting for D049.
use super::Input;
use super::plan::{self, Plan};
use crate::order_check::{Result, require};

pub(super) const PB_BYTES: u128 = 1_000_000_000_000_000;
pub(super) const PAGE_BYTES: u128 = 4096;
pub(super) const GUARD_READ_BYTES: u128 = 4160;
pub(super) const ROOT_COPIES: u128 = 3;
pub(super) const ROOT_ROUTE_BYTES: u128 = 66;
pub(super) const HAS_ROOT_PAGES: u128 = 4;
pub(super) const SLOW_PCT: u128 = 25;
pub(super) const FIRST_UNIT_BPS: u128 = 450_000_000_000 / 900;
pub(super) const N_SITES: [u128; 11] = [4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128];
pub(super) const K_VALUES: [u128; 4] = [1, 2, 3, 4];
pub(super) const GUARDED_BUDGET_NS: u64 = 75_520;
pub(super) const DEFAULT_BUDGET_NS: u64 = 120_832;
pub(super) const POINT_PAYLOADS: [u64; 2] = [4096, 472];
pub(super) const SCREEN_NAMES: [&str; 6] = [
    "pool",
    "source",
    "fast_link",
    "slow_link",
    "ingress",
    "target",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Private,
    Shared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placement {
    pub kind: Kind,
    pub n: u128,
    pub k: u128,
}

impl Placement {
    pub(super) fn all() -> Vec<Self> {
        let mut out = vec![Self {
            kind: Kind::Private,
            n: 3,
            k: 1,
        }];
        for k in K_VALUES {
            for n in N_SITES {
                if n >= k + 2 {
                    out.push(Self {
                        kind: Kind::Shared,
                        n,
                        k,
                    });
                }
            }
        }
        out
    }

    pub(super) fn kind_name(self) -> &'static str {
        match self.kind {
            Kind::Private => "Private",
            Kind::Shared => "Shared",
        }
    }

    pub(super) fn withholding(self) -> bool {
        self.kind == Kind::Shared
    }

    pub(super) fn donors(self) -> u128 {
        match self.kind {
            Kind::Private => 2,
            Kind::Shared => self.n - 2,
        }
    }

    pub(super) fn fast_available(self) -> Option<u128> {
        match self.kind {
            Kind::Private => None,
            Kind::Shared => Some(self.n - 3),
        }
    }

    pub(super) fn factor_num(self) -> Result<u128> {
        let extra = plan::mul(2, plan::sub(self.k, 1)?)?;
        plan::add(self.n, extra)
    }

    pub(super) fn shards(self) -> u128 {
        self.k + 2
    }
}

pub(super) fn borrow_rate(p: &Plan) -> Result<u128> {
    let post = plan::add(
        plan::mul(p.posting_bytes, p.workload.postings)?,
        plan::mul(p.term_bytes, p.workload.vocabulary)?,
    )?;
    plan::ceil_div(plan::mul(p.payload_bps, post)?, p.workload.bytes)
}

#[derive(Clone, Debug)]
pub(super) struct Base {
    pub b: u128,
    pub d: u128,
    pub borrow: u128,
    pub root_copy: u128,
    pub hot_one_copy: u128,
    pub hot_four_copies: u128,
    pub fragment_bytes: u128,
    pub fragment_rate: u128,
    pub borrow_share: u128,
    pub cold_share_rate: u128,
    pub cold_data_rate: u128,
    pub cold_root_rate: u128,
    pub cold_total_rate: u128,
    pub total_seconds: u128,
    pub cold_seconds: u128,
    pub cold_data_inventory: u128,
    pub cold_root_inventory: u128,
    pub per_site_data_inventory: u128,
    pub per_site_root_inventory: u128,
    pub per_site_cold_inventory: u128,
    pub total_stored_inventory: u128,
    pub audit: u128,
    pub hot_audit_own: u128,
    pub cold_audit_own: u128,
    pub hot_repair: u128,
    pub c_data: u128,
    pub c_root: u128,
    pub abandoned: u128,
    pub relocation_daily: u128,
    pub erasure_daily: u128,
    pub relocation_rate: u128,
    pub erasure_rate: u128,
    pub rewrite: u128,
    pub range_rate: u128,
    pub stats_guarded: u128,
    pub hot_write: u128,
    pub hot_verify: u128,
    pub conversion: u128,
    pub subscriber: u128,
}

impl Base {
    pub(super) fn reserve_first_unit(&mut self) -> Result<()> {
        let cold = FIRST_UNIT_BPS.saturating_sub(self.hot_repair);
        if plan::add(self.c_data, self.c_root)? < cold {
            let scale =
                |bytes| plan::ceil_div(plan::mul(cold, bytes)?, self.per_site_cold_inventory);
            self.c_data = self.c_data.max(scale(self.per_site_data_inventory)?);
            self.c_root = self.c_root.max(scale(self.per_site_root_inventory)?);
        }
        require(
            plan::sum(&[self.hot_repair, self.c_data, self.c_root])? >= FIRST_UNIT_BPS,
            "missing first-unit restoration reservation",
        )
    }

    pub(super) fn compute(input: &Input, p: &Plan, pl: Placement, pb: u128) -> Result<Self> {
        Self::with_cold(input, p, pl, pb, None)
    }

    pub(super) fn with_cold(
        input: &Input,
        p: &Plan,
        pl: Placement,
        pb: u128,
        packing: Option<(u128, u128, u128)>,
    ) -> Result<Self> {
        let useful = u128::from(input.useful);
        let bytes = u128::from(input.bytes);
        let hits = u128::from(input.hits);
        let pages = u128::from(input.pages);
        require(
            useful > 0
                && bytes > 0
                && bytes.is_multiple_of(PAGE_BYTES)
                && hits > 0
                && pages >= hits,
            "invalid D049 archive input",
        )?;
        let u = p.payload_bps;
        let borrow = borrow_rate(p)?;
        let b = plan::ceil_div(plan::mul(u, bytes)?, useful)?;
        let d = plan::add(
            plan::ceil_div(plan::mul(u, plan::add(bytes, PAGE_BYTES)?)?, useful)?,
            borrow,
        )?;
        let archive_pages = plan::ceil_div(bytes, PAGE_BYTES)?;
        let shard_pages = plan::ceil_div(archive_pages, pl.k)?;
        let (cold_useful, fragment_bytes, root_bytes) =
            packing.unwrap_or((useful, plan::mul(shard_pages, PAGE_BYTES)?, PAGE_BYTES));
        let fragment_rate = plan::ceil_div(plan::mul(u, fragment_bytes)?, cold_useful)?;
        let borrow_share = plan::ceil_div(borrow, pl.k)?;
        let raw_share = plan::add(fragment_rate, borrow_share)?;
        let cold_share_rate = plan::cold_guard(raw_share)?;
        let cold_data_rate = plan::mul(pl.shards(), cold_share_rate)?;
        let root_copy = plan::ceil_div(
            plan::mul(u, plan::add(root_bytes, ROOT_ROUTE_BYTES)?)?,
            cold_useful,
        )?;
        let cold_root_rate = plan::mul(ROOT_COPIES, root_copy)?;
        let cold_total_rate = plan::add(cold_data_rate, cold_root_rate)?;
        let total_seconds = plan::mul(pb, PB_BYTES)? / u;
        require(total_seconds > p.hot_seconds, "cold history is empty")?;
        let cold_seconds = plan::sub(total_seconds, p.hot_seconds)?;
        let hot_one_copy = plan::mul(d, p.hot_seconds)?;
        let hot_four_copies = plan::mul(4, hot_one_copy)?;
        let cold_data_inventory = plan::mul(cold_data_rate, cold_seconds)?;
        let cold_root_inventory = plan::mul(cold_root_rate, cold_seconds)?;
        let total_stored_inventory = plan::add(
            hot_four_copies,
            plan::add(cold_data_inventory, cold_root_inventory)?,
        )?;
        let per_site_data_inventory = plan::ceil_div(cold_data_inventory, pl.n)?;
        let per_site_root_inventory = plan::ceil_div(cold_root_inventory, pl.n)?;
        let per_site_cold_inventory = plan::add(per_site_data_inventory, per_site_root_inventory)?;
        let audit = plan::ceil_div(total_stored_inventory, p.audit_seconds)?;
        let hot_audit_own = plan::ceil_div(hot_one_copy, p.audit_seconds)?;
        let cold_audit_own = plan::ceil_div(per_site_cold_inventory, p.audit_seconds)?;
        let hot_repair = plan::ceil_div(hot_one_copy, p.repair_seconds)?;
        let c_data = plan::ceil_div(per_site_data_inventory, p.repair_seconds)?;
        let c_root = plan::ceil_div(per_site_root_inventory, p.repair_seconds)?;
        let abandoned = plan::ceil_div(plan::mul(d, p.abandoned_ppm)?, 1_000_000)?;
        let relocation_daily = plan::ceil_div(
            plan::mul(total_stored_inventory, p.rewrite_ppm_day)?,
            1_000_000,
        )?;
        let erasure_daily = plan::ceil_div(
            plan::mul(total_stored_inventory, p.erase_ppm_day)?,
            1_000_000,
        )?;
        let relocation_rate = plan::ceil_div(relocation_daily, p.shift_seconds)?;
        let erasure_rate = plan::ceil_div(erasure_daily, p.shift_seconds)?;
        let rewrite = plan::add(relocation_rate, erasure_rate)?;
        let stats_raw = plan::mul(plan::mul(p.scope_runs, p.docs_per_run)?, p.visible_bytes)?;
        let stats_guarded = plan::guarded(stats_raw)?;
        let range_rate = plan::guarded(p.range_bps)?;
        Ok(Self {
            b,
            d,
            borrow,
            root_copy,
            hot_one_copy,
            hot_four_copies,
            fragment_bytes,
            fragment_rate,
            borrow_share,
            cold_share_rate,
            cold_data_rate,
            cold_root_rate,
            cold_total_rate,
            total_seconds,
            cold_seconds,
            cold_data_inventory,
            cold_root_inventory,
            per_site_data_inventory,
            per_site_root_inventory,
            per_site_cold_inventory,
            total_stored_inventory,
            audit,
            hot_audit_own,
            cold_audit_own,
            hot_repair,
            c_data,
            c_root,
            abandoned,
            relocation_daily,
            erasure_daily,
            relocation_rate,
            erasure_rate,
            rewrite,
            range_rate,
            stats_guarded,
            hot_write: plan::mul(4, d)?,
            hot_verify: plan::mul(2, d)?,
            conversion: d,
            subscriber: plan::mul(4, b)?,
        })
    }
}
