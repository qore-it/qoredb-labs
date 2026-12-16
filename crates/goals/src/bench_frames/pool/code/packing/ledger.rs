//! Independent proof accounting from the physical offset table and link identities.
use super::*;

#[derive(Serialize)]
pub(super) struct Sample {
    pub shared: bool,
    pub counters: Value,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Bill {
    pub points: u64,
    pub selected: u64,
    pub parent: u64,
    pub anchors: u64,
    pub directories: u64,
    pub repeated: u64,
}

impl Bill {
    pub fn add(&mut self, inv: &Inventory, i: usize, record: u64, count: u64) {
        self.points += count;
        self.selected += count * inv.sizes[i].0;
        self.directories += count * record;
        if let Some(anchor) = inv.frames[i].anchor {
            self.anchors += count;
            self.parent += count * inv.sizes[anchor as usize - 1].0;
            self.repeated += count * record;
        }
    }

    pub fn charged(&self, shared: bool) -> u64 {
        self.directories + if shared { 0 } else { self.repeated }
    }

    pub fn verify(
        &self,
        actual: &Value,
        id: StoreId,
        head: u64,
        through: u64,
        shared: bool,
    ) -> Result<()> {
        let reuses = if shared { self.anchors } else { 0 };
        let frames = self.points + self.anchors;
        let expected = json!({
            "store_id":id,"head":head,"through":through,"mode":"frame","shared":shared,
            "catalog_lookups":frames-reuses,"catalog_bytes":self.charged(shared),
            "cache_lookups":0,"cache_bytes":0,
            "frame_reads":frames,"frame_bytes":self.selected+self.parent,
            "anchor_reads":self.anchors,"anchor_bytes":self.parent,
            "reuses":reuses,"reused_bytes":if shared{self.repeated}else{0},
        });
        ensure(
            *actual == expected,
            "proof lookup, span or anchor counters differ from physical inventory",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharing_reduces_lookups_not_verified_frame_work() {
        let b = Bill {
            points: 4,
            selected: 1200,
            parent: 4100,
            anchors: 2,
            directories: 1040,
            repeated: 520,
        };
        let id = StoreId([3; 16]);
        let mut shared = json!({"store_id":id,"head":14,"through":8,"mode":"frame","shared":true,
            "catalog_lookups":4,"catalog_bytes":1040,"cache_lookups":0,"cache_bytes":0,
            "frame_reads":6,"frame_bytes":5300,"anchor_reads":2,"anchor_bytes":4100,
            "reuses":2,"reused_bytes":520});
        b.verify(&shared, id, 14, 8, true).unwrap();
        for key in [
            "catalog_lookups",
            "anchor_reads",
            "reuses",
            "frame_bytes",
            "reused_bytes",
            "cache_bytes",
            "head",
            "through",
        ] {
            let mut forged = shared.clone();
            forged[key] = json!(u64::MAX);
            assert!(b.verify(&forged, id, 14, 8, true).is_err());
        }
        shared["shared"] = json!(false);
        assert!(b.verify(&shared, id, 14, 8, false).is_err());
        shared["catalog_lookups"] = json!(6);
        shared["catalog_bytes"] = json!(1560);
        shared["reuses"] = json!(0);
        shared["reused_bytes"] = json!(0);
        b.verify(&shared, id, 14, 8, false).unwrap();
        shared["catalog_bytes"] = json!(1561);
        assert!(b.verify(&shared, id, 14, 8, false).is_err());
    }
}
