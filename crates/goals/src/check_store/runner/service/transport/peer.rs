use super::*;

impl Peer {
    pub fn rpc(&mut self, request: Value) -> Result<Value> {
        let op = request
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("request")
            .to_owned();
        self.call(&op, |c| c.call(request))
    }

    fn call(
        &mut self,
        op: &str,
        request: impl FnOnce(&mut Connection) -> Result<Value>,
    ) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        request(&mut self.connection).map_err(|error| invalid(&format!("{op}: {error}")))
    }

    pub fn tier(&mut self) -> Result<Value> {
        self.call("tier", Connection::tier)
    }

    pub fn tier_reads(&mut self) -> Result<Value> {
        self.call("tier_reads", Connection::tier_reads)
    }

    pub fn tier_proofs(&mut self) -> Result<Value> {
        self.call("tier_proofs", Connection::tier_proofs)
    }

    pub fn tier_cache(&mut self) -> Result<Value> {
        self.call("tier_cache", Connection::tier_cache)
    }

    pub fn tier_mirror(&mut self) -> Result<Value> {
        self.call("tier_mirror", Connection::tier_mirror)
    }

    pub fn tier_pool(&mut self) -> Result<Value> {
        self.call("tier_pool", Connection::tier_pool)
    }

    pub fn tier_code(&mut self) -> Result<Value> {
        self.call("tier_code", Connection::tier_code)
    }

    pub fn code_placement(&mut self) -> Result<Value> {
        self.call("code_placement", Connection::code_placement)
    }

    pub fn code_window(&mut self) -> Result<Value> {
        self.call("code_window", Connection::code_window)
    }

    pub fn code_scrub(&mut self) -> Result<Value> {
        self.call("code_scrub", Connection::code_scrub)
    }

    pub fn code_extents(&mut self) -> Result<Value> {
        self.call("code_extents", Connection::code_extents)
    }

    pub fn code_workers(&mut self) -> Result<Value> {
        self.call("code_workers", Connection::code_workers)
    }

    pub fn code_scrub_return(&mut self, group: u8) -> Result<bool> {
        let value = self.call("code_scrub_return", |c| {
            c.code_scrub_return(group).map(Value::Bool)
        })?;
        value
            .as_bool()
            .ok_or_else(|| invalid("code_scrub_return is not a bool"))
    }

    pub fn compaction(&mut self) -> Result<Value> {
        self.call("compaction", Connection::compaction)
    }

    pub fn packing(&mut self) -> Result<Value> {
        self.call("packing", Connection::packing)
    }

    pub fn packing_plan(&mut self) -> Result<Value> {
        self.call("packing_plan", Connection::packing_plan)
    }
}
