use super::*;

#[derive(Clone, Copy)]
pub(in crate::bench_frames::pool::code::packing::demand::placement::window) struct Policy {
    pub label: &'static str,
    pub batch: usize,
    pub lanes: usize,
    pub grouped: bool,
}

impl Policy {
    pub fn check(
        self,
        t: &Trial<'_>,
        c: &mut Connection,
        head: u64,
        phases: usize,
    ) -> Result<Value> {
        let sizes = if self.grouped {
            t.inv.extent_counts.clone()
        } else {
            vec![1; t.items.len()]
        };
        let mut max_bytes = 0;
        let mut start = 0;
        for chunk in sizes.chunks(self.batch) {
            let end = start + chunk.iter().sum::<usize>();
            max_bytes = max_bytes.max(t.items[start..end].iter().map(|o| o.bytes).sum::<u64>());
            start = end;
        }
        let turns = sizes.len().div_ceil(self.batch) * phases;
        let actual = c.code_workers()?;
        let timing = |key: &str| {
            actual[key]
                .as_u64()
                .ok_or_else(|| GoalError::Invalid(format!("missing worker {key}")))
        };
        let total = timing("scrub_us")?;
        let max = timing("max_scrub_us")?;
        let expected = json!({"store_id":t.id,"head":head,"transfers":0,"max_transfer_bytes":0,"max_transfer_ranges":0,
            "scrub_batch":self.batch,"scrub_lanes":self.lanes,"turns":turns,"units":phases*sizes.len(),
            "max_batch_units":sizes.len().min(self.batch),"max_live_lanes":self.lanes.min(sizes.len()),
            "max_batch_bytes":max_bytes,"scrub_us":total,"max_scrub_us":max});
        ensure(
            actual == expected
                && max <= total
                && u128::from(total) <= turns as u128 * u128::from(max),
            "physical scrub concurrency, covered units or work did not match scheduled batches",
        )?;
        Ok(actual)
    }

    pub(super) fn exercise(
        self,
        t: &Trial<'_>,
        base: &scrub::Config,
        study: &Study<'_>,
        run: &Observation,
    ) -> Result<Value> {
        let mut config = base.clone();
        config.workers = Some(self);
        let mut rows = Vec::new();
        let mut times = Vec::new();
        let mut held = Vec::new();
        let mut foreground = Vec::new();
        let mut parked = Vec::new();
        let mut overlap = 0;
        let mut order = (0..4)
            .flat_map(|group| {
                (0..4)
                    .filter(move |&held| held != group)
                    .map(move |held| scrub::Outage { group, held })
            })
            .collect::<Vec<_>>();
        if base.reverse {
            order.reverse();
        }
        for loss in order {
            let marker = run.schedule.marker + if self.grouped { 64 } else { 0 };
            let row = scrub::live_scrub::observe(t, study.history, loss, &config, marker)?;
            let worker = &row["workers"]["repair"];
            let elapsed = worker["scrub_us"].as_u64().expect("verified turn timing");
            times.push(elapsed);
            held.push(
                row["open_to_waiting_upper_us"]
                    .as_u64()
                    .expect("observed repair"),
            );
            foreground.push(
                row["mixed"]["writer"]["p95_us"]
                    .as_u64()
                    .expect("observed commits"),
            );
            parked.push(
                row["parked_mixed"]["writer"]["p95_us"]
                    .as_u64()
                    .expect("control commits"),
            );
            overlap += usize::from(row["observed_progress"] == true);
            rows.push(row);
        }
        let first = &rows[0]["workers"]["repair"];
        let turns = first["turns"].as_u64().expect("verified turns");
        let lanes = first["max_live_lanes"].as_u64().expect("verified lanes");
        let cost = billing::price(study, run, base.interval_ms, turns, lanes, &rows)?;
        Ok(
            json!({"label":self.label,"grouped":self.grouped,"batch":self.batch,"lanes":self.lanes,
            "turns":turns,"max_live_lanes":lanes,"units":first["units"],"max_batch_bytes":first["max_batch_bytes"],
            "median_scrub_us":median(&mut times),"median_observed_repair_us":median(&mut held),
            "median_commit_p95_us":median(&mut foreground),"median_parked_commit_p95_us":median(&mut parked),
            "progress_during_mixed":overlap,"cost":cost,"outages":rows}),
        )
    }
}

fn median(v: &mut [u64]) -> u64 {
    v.sort_unstable();
    v[(v.len() - 1) / 2].midpoint(v[v.len() / 2])
}
