use super::*;

#[derive(Debug, Clone)]
pub(super) struct Geometry {
    pub ends: Vec<u64>,
    pub routes: Vec<u64>,
    pub witnesses: Vec<u64>,
    pub cold: Value,
    pub point: Value,
    pub hashes: Vec<[u64; 12]>,
    pub starting: u64,
    pub linked: u64,
    pub prefix_h: u64,
    pub first_peak: u64,
    pub control_target: u64,
    pub control_peak: u64,
}

pub(super) const ROOT: u64 = 173;

impl Geometry {
    pub fn new(a: &Arm<'_>) -> Result<Self> {
        let counts = &a.plan.counts;
        let depth = counts.len().next_power_of_two().ilog2() as u64;
        let routes: Vec<_> = counts
            .iter()
            .map(|&n| 96 + 5 * n as u64 + 36 + 32 * depth)
            .collect();
        let mut witnesses = vec![40; counts.len()];
        let mut hashes = vec![[0; 12]; counts.len()];
        for (path, bytes) in &a.plan.files {
            let slot = path
                .parent()
                .and_then(Path::to_str)
                .and_then(|s| s.strip_prefix("slot-"))
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|i| *i < 2 * a.groups)
                .ok_or_else(|| invalid("invalid oracle slot"))?;
            let index = a.plan.file_units[path];
            hashes[index][slot] = bytes.len() as u64;
            witnesses[index] += 32;
        }
        let mut point_bytes = 0u64;
        let mut point_reads = 0u64;
        let mut at = 0;
        let mut ends = Vec::new();
        for (&n, &bytes) in counts.iter().zip(&routes) {
            for frame in &a.run.subject.inventory.frames[at..at + 6 * n] {
                let visits = u64::from(a.groups != 4) * (1 + u64::from(frame.anchor.is_some()));
                point_bytes += bytes * visits;
                point_reads += visits;
            }
            at += 6 * n;
            ends.push(at as u64);
        }
        let starting = if a.groups == 4 {
            0
        } else {
            routes[0] + routes[routes.len() - 1]
        };
        let linked = if a.groups == 4 { 0 } else { 2 };
        let mut loads = [[0u64; 12]; 12];
        for (i, roles) in a.plan.roles.iter().take(counts[0]).enumerate() {
            let bytes = a.plan.objects[i].length.div_ceil(a.groups as u64 - 2);
            for &x in roles {
                for &y in roles {
                    if x != y {
                        loads[x][y] += bytes;
                    }
                }
            }
        }
        let mut repeated = 0;
        let mut normal = 0;
        for (i, row) in a.plan.links.iter().enumerate() {
            for (j, &b) in row.iter().enumerate() {
                normal = normal.max(b);
                repeated = repeated.max(b + loads[i][j]);
            }
        }
        let first_peak = repeated - normal;
        let control_target = a
            .plan
            .objects
            .iter()
            .take(counts[0])
            .map(|o| o.length.div_ceil(2))
            .sum();
        let control_peak = native::restart_peak(a);
        let prefix_h = hashes[0][0] + hashes[0][1];
        let cold = json!({"root_bytes":ROOT,"route_reads":linked,"route_bytes":starting,
            "witness_reads":0,"witness_bytes":0});
        Ok(Self {
            ends,
            routes,
            witnesses,
            cold,
            point: json!({"reads":point_reads,"bytes":point_bytes}),
            hashes,
            starting,
            linked,
            prefix_h,
            first_peak,
            control_target,
            control_peak,
        })
    }
    pub fn total_routes(&self) -> u64 {
        self.routes.iter().sum()
    }
    pub fn total_witnesses(&self) -> u64 {
        self.witnesses.iter().sum()
    }

    pub fn count(&self, rows: std::ops::Range<usize>, rechecked: usize) -> Value {
        json!({"root_bytes":ROOT,"route_reads":self.linked+rows.len() as u64,
            "route_bytes":self.starting+self.routes[rows].iter().sum::<u64>(),
            "witness_reads":rechecked,"witness_bytes":self.witnesses[..rechecked].iter().sum::<u64>()})
    }

    pub fn prefix(&self, group: usize, units: usize) -> Value {
        let files = &self.hashes[..units];
        let slots = files
            .iter()
            .flat_map(|unit| unit[2 * group..2 * group + 2].iter().copied());
        let through = self.ends[units - 1];
        json!({"through":through,"ranges":through/6,"extents":units,
            "files":slots.clone().filter(|s|*s>0).count(),"read_bytes":slots.sum::<u64>(),
            "route_bytes":self.routes[..units].iter().sum::<u64>(),
            "witness_bytes":self.witnesses[..units].iter().sum::<u64>()})
    }
}
