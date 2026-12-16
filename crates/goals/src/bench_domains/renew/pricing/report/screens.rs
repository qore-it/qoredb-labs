//! The four budget windows a renewal plan is measured against.
use super::super::arithmetic::{Res, fits, fraction};
use super::super::arm::Arm;
use super::super::plans::Plan;

pub(super) struct Screens {
    pub(super) shared: u64,
    pub(super) link: u64,
    pub(super) usable_shared: u64,
    pub(super) usable_link: u64,
    pub(super) quarter_link: u64,
    pub(super) usable_150_shared: u64,
    pub(super) usable_150_link: u64,
    pub(super) equal_shared: u64,
    pub(super) equal_link: u64,
}

impl Screens {
    pub(super) fn read(arm: &Arm) -> Res<Self> {
        Ok(Self {
            shared: arm.shared_budget,
            link: arm.link_budget,
            usable_shared: fraction(arm.shared_budget, 4, 5, "usable shared budget")?,
            usable_link: fraction(arm.link_budget, 4, 5, "usable link budget")?,
            quarter_link: fraction(arm.link_budget, 1, 5, "quarter link budget")?,
            usable_150_shared: fraction(
                fraction(arm.shared_budget, 3, 2, "1.5x shared budget")?,
                4,
                5,
                "1.5x usable shared budget",
            )?,
            usable_150_link: fraction(
                fraction(arm.link_budget, 3, 2, "1.5x link budget")?,
                4,
                5,
                "1.5x usable link budget",
            )?,
            equal_shared: fraction(arm.shared_budget, arm.groups, 4, "equal-cost shared budget")?,
            equal_link: fraction(arm.link_budget, arm.groups, 4, "equal-cost link budget")?,
        })
    }

    pub(super) fn fits_at_1x(&self, plan: &Plan) -> bool {
        fits(plan.shared, self.shared, 1, 1) && fits(plan.link, self.link, 1, 1)
    }

    pub(super) fn fits_at_150(&self, plan: &Plan) -> bool {
        fits(plan.shared, self.shared, 3, 2) && fits(plan.link, self.link, 3, 2)
    }

    pub(super) fn fits_at_equal_cost(&self, plan: &Plan, groups: u64) -> bool {
        fits(plan.shared, self.shared, groups, 4) && fits(plan.link, self.link, groups, 4)
    }

    pub(super) fn fits_slow_link(&self, plan: &Plan) -> bool {
        fits(plan.link, self.link, 1, 4)
    }
}
