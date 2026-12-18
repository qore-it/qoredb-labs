use super::*;
use data::Bill;
use encoding::Expected;

pub(super) fn charge(layout: Layout, b: &Expected, mode: usize) -> Bill {
    let k = b.packs.len() - 2;
    let stripes = b.packs[0].len() / PAGE;
    let hits = b
        .committed
        .iter()
        .flat_map(|&(_, first, width)| (first..first + width).map(move |i| (i, first, width)))
        .collect::<Vec<_>>();
    let mut scanned = BTreeSet::new();
    let mut bill = Bill {
        requests: hits.len() as u64,
        ..Bill::default()
    };
    for batch in hits.chunks(if mode == 2 { 8 } else { 1 }) {
        let mut blocks = BTreeSet::new();
        for &request in batch {
            let (target, start, len) = if mode == 3 { hits[0] } else { request };
            let (at, count) = if mode == 0 { (start, len) } else { (target, 1) };
            for i in at..at + count {
                let first = if layout == Layout::Dense {
                    i * 472
                } else {
                    i / 8 * PAGE + i % 8 * 472
                };
                blocks.insert(first / PAGE);
                blocks.insert((first + 471) / PAGE);
            }
        }
        for page in blocks {
            let lane = page % k;
            let read = if mode == 4 && lane < 2 {
                2..k + 2
            } else {
                lane..lane + 1
            };
            for role in read {
                scanned.insert((role, page / k));
                bill.physical += 1;
                bill.roles[role] += 1;
            }
        }
    }
    bill.credited = scanned.len() as u64;
    bill.unavailable = if mode == 4 { (2 * stripes) as u64 } else { 0 };
    bill.scrubbed = ((k + 2) * stripes) as u64 - bill.unavailable - bill.credited;
    bill
}

#[derive(Default)]
struct Counter {
    reads: u64,
    credit: u64,
    scrub: u64,
    debt: u64,
    query_ns: u64,
    scrub_ns: u64,
}

#[derive(Default)]
pub(super) struct Totals {
    pack: u64,
    root: u64,
    root_rounded: u64,
    meta: u64,
    body: u64,
    writes: u64,
    hits: u64,
    stage: u64,
    open: u64,
    recovery: u64,
    largest: u64,
    sweeps: [Counter; 5],
}

impl Totals {
    pub fn record(
        &mut self,
        layout: Layout,
        c: &data::Case,
        b: &Expected,
        docs: &[Value],
    ) -> Result<()> {
        require(
            !docs.is_empty()
                && c.sweeps.len() == 5
                && [c.install_ns, c.ready_ns, c.recovered_ns]
                    .into_iter()
                    .all(|t| (1..=CLOCK).contains(&t)),
            "invalid acquisition or missing sweep",
        )?;
        let normal = sha256_hex(&serde_json::to_vec(docs)?);
        let repeated = sha256_hex(&serde_json::to_vec(&vec![&docs[0]; docs.len()])?);
        for (i, (s, sum)) in c.sweeps.iter().zip(&mut self.sweeps).enumerate() {
            let expected = charge(layout, b, i);
            require(
                s.bill == expected,
                "wrong page charges, verification credit or missing coverage",
            )?;
            require(
                s.values_sha256 == if i == 3 { &repeated } else { &normal }.as_str(),
                "wrong version, text or previous link",
            )?;
            require(
                (1..=CLOCK).contains(&s.read_ns)
                    && s.scrub_ns <= CLOCK
                    && (s.scrub_ns > 0 || expected.scrubbed == 0),
                "missing read or audit time",
            )?;
            sum.reads += expected.physical;
            sum.credit += expected.credited;
            sum.scrub += expected.scrubbed;
            sum.debt += expected.unavailable;
            sum.query_ns += s.read_ns;
            sum.scrub_ns += s.scrub_ns;
        }
        let pack = b.packs[0].len() as u64;
        let root = b.root.len() as u64;
        self.pack += pack;
        self.root += root;
        self.root_rounded += root.next_multiple_of(PAGE as u64);
        self.largest = self.largest.max(pack * b.packs.len() as u64 + 3 * root);
        self.meta += b.metadata as u64;
        self.body += b.bytes as u64;
        self.hits += docs.len() as u64;
        self.writes += b.writes as u64;
        self.stage += c.install_ns;
        self.open += c.ready_ns;
        self.recovery += c.recovered_ns;
        Ok(())
    }

    pub fn finish(&self, shape: Shape, a: &Arm) -> Result<(Value, Physical)> {
        let copies = (a.k + 2) as u64;
        let storage = self.pack * copies + 3 * self.root;
        let names = ["whole", "direct", "ordered8", "concentrated", "degraded"];
        let sweeps=names.into_iter().zip(&self.sweeps).map(|(name,p)|{
            json!({"name":name,"read_pages":p.reads,"verified_once":p.credit,"scrub_pages":p.scrub,
                "unavailable":p.debt,"read_ns":p.query_ns,"scrub_ns":p.scrub_ns})
        }).collect::<Vec<_>>();
        let physical = Physical {
            shape,
            layout: a.layout,
            k: a.k,
            cohorts: a.cohorts,
            hits: self.hits,
            fragment: self.pack,
            root: self.root_rounded,
            largest: self.largest,
            reads: std::array::from_fn(|i| self.sweeps[i].reads),
            credit: std::array::from_fn(|i| self.sweeps[i].credit),
        };
        let value = json!({"shape":shape,"layout":a.layout,"cohorts":a.cohorts,"k":a.k,"generations":a.cases.len(),
            "requests":self.hits,"all_values":self.writes,"metadata_bytes":self.meta,"body_bytes":self.body,
            "root_bytes":self.root,"pack_bytes":self.pack,"retained_bytes":storage,
            "allocated_page_bytes":self.pack*copies+3*self.root_rounded,
            "warm_acquisition_bytes":self.pack*copies+self.root,"degraded_acquisition_bytes":self.pack*a.k as u64+self.root,
            "build_ns":a.build_ns,"install_ns":self.stage,"acquire_ns":self.open,"degraded_ns":self.recovery,
            "repair":{"donor_bytes":a.k*PAGE,"cloned":a.replacement.cloned,"written":a.replacement.written,
                "checked":a.replacement.checked,"elapsed_ns":a.replacement.elapsed_ns},
            "worst_full_replacement_bytes":self.largest,"sweeps":sweeps});
        Ok((value, physical))
    }
}
