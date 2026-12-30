//! Mutable publication state around selected root and staged page plans.
use super::codec::{Capsule, FRONT};
use super::files;
use super::install;
use super::root::{Gate, Meter, Result, Root};
use std::path::Path;

pub struct Trial<'a> {
    pub cold: &'a Path,
    pub homes: [&'a Path; 2],
    pub gate: Gate,
    pub root: Root,
    pub meter: Meter,
}

impl<'a> Trial<'a> {
    pub fn open(&mut self, home: &Path) -> Result<files::Home> {
        files::open(home, self.cold, &self.gate, &mut self.meter)
    }

    pub fn open_site(&mut self, index: usize) -> Result<files::Home> {
        files::open(self.homes[index], self.cold, &self.gate, &mut self.meter)
    }

    pub fn hit(
        &mut self,
        home: &files::Home,
        side: bool,
        id: &str,
        intent: Option<&str>,
    ) -> Result<Option<(u64, Capsule)>> {
        let pending = home.resolve(&self.gate, side, id, &mut self.meter)?;
        home.finish(&self.gate, pending, intent)
    }

    pub fn append(&mut self, capsule: Capsule) -> Result<()> {
        self.gate.check_root(&self.root)?;
        let coverage = self.root.coverage()?;
        if capsule.position <= coverage {
            let home = self.open_site(0)?;
            let id = std::str::from_utf8(&capsule.name[9..]).map_err(|_| "bad request")?;
            let previous = self.hit(&home, capsule.scope == 2, id, Some(&capsule.intent_hex()))?;
            if previous == Some((capsule.position, capsule)) {
                return Ok(());
            }
            return Err("decision gap");
        }
        if Some(capsule.position) != coverage.checked_add(1) {
            return Err("decision gap");
        }
        if self.root.front.len() >= FRONT {
            return Err("front full");
        }
        if files::contains(self.cold, &self.root, &capsule.name, &mut self.meter)?.is_some() {
            return Err("dup-member");
        }
        let mut next = self.root.clone();
        install::append_checked(self.cold, &self.root, &mut next, &capsule, &mut self.meter)?;
        next.front.push(capsule);
        install::check_transition(&self.root, &next)?;
        self.gate
            .publish(&self.root, &next, &self.homes, &mut self.meter)?;
        self.root = next;
        Ok(())
    }

    pub fn stage(&mut self) -> Result<Option<files::Plan>> {
        files::stage_flush(self.cold, &self.root, &self.gate, &mut self.meter)
    }

    pub fn publish(&mut self, plan: &files::Plan) -> Result<()> {
        files::publish_plan(
            self.cold,
            &mut self.gate,
            plan,
            &self.homes,
            &mut self.meter,
        )?;
        self.root = plan.after.clone();
        files::retire(
            self.cold,
            &self.gate,
            &plan.before,
            &self.root,
            &mut self.meter,
        )
    }

    pub fn abandon(&mut self, plan: &files::Plan) -> Result<()> {
        files::abandon_plan(self.cold, &self.gate, &self.root, plan, &mut self.meter)
    }

    pub fn flush(&mut self) -> Result<()> {
        let Some(plan) = self.stage()? else {
            return Err("empty front");
        };
        self.publish(&plan)
    }
}
