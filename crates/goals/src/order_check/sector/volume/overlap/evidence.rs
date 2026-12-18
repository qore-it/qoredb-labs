use super::*;

pub(in crate::order_check::sector::volume) struct State {
    pub masks: [u8; 2],
    pub banks: [u8; 2],
    pub number: u64,
}

impl State {
    pub fn initial() -> Self {
        Self {
            masks: [3, 12],
            banks: [0, 0],
            number: 0,
        }
    }
    pub fn advance(&mut self, i: usize, r: usize) {
        self.masks[i] &= !(1 << r);
        self.banks[i] ^= 1 << r;
        self.number += 1;
    }
}

struct Half {
    packs: [Vec<u8>; 5],
    keys: Vec<u8>,
    root: Vec<u8>,
}

pub(in crate::order_check::sector::volume) struct Layout {
    pub dense: bool,
    pub traces: Vec<access::Trace>,
    pub pack: u64,
    pub keys: u64,
    pub root: u64,
    answer: String,
    header: Vec<u8>,
    halves: Vec<Half>,
}

fn immutable(p: &Path, bytes: &[u8], seen: &mut BTreeSet<(u64, u64)>) -> Result<()> {
    let m = p.symlink_metadata()?;
    require(
        m.is_file() && m.nlink() == 1 && m.mode() & 0o222 == 0,
        "overlap immutable: file",
    )?;
    physical(p, bytes, seen)
}

fn directory(path: &Path, count: usize) -> Result<()> {
    let m = path.symlink_metadata()?;
    require(
        m.is_dir() && m.mode() & 0o022 == 0,
        "overlap immutable: directory",
    )?;
    inventory(path, count)
}

impl Layout {
    pub fn new(h: &trial::History, domain: [u8; 16]) -> Result<Self> {
        let series = irregular(domain, h.dense)?;
        let parts = encoding::sequence(domain, 3, wire::EPOCH, &series.rows)?;
        let mut halves = vec![];
        require(parts.len() == wire::GROUP, "overlap source: segment count")?;
        for p in parts.as_chunks::<4>().0 {
            halves.push(Half {
                packs: std::array::from_fn(|r| {
                    p.iter().flat_map(|s| s.packs[r].iter().copied()).collect()
                }),
                keys: p.iter().flat_map(|s| s.routes.iter().copied()).collect(),
                root: p.iter().flat_map(|s| s.root.iter().copied()).collect(),
            });
        }
        require(
            halves.len() == 2
                && sha256_hex(&[halves[0].root.as_slice(), &halves[1].root].concat())
                    == h.root_sha256,
            "overlap source: wrong roots",
        )?;
        let pack = halves[0].packs[0].len();
        let keys = halves[0].keys.len();
        let root = halves[0].root.len();
        require(
            halves.iter().all(|half| {
                half.keys.len() == keys
                    && half.root.len() == root
                    && half.packs.iter().all(|v| v.len() == pack)
            }),
            "overlap source: geometry",
        )?;
        let Probe::Answers(answer) = fence::witness(&series)? else {
            return Err(bad("missing cut-one witness"));
        };
        let mut header = b"QDBSLOT1".to_vec();
        header.extend(domain);
        header.extend(wire::EPOCH.to_le_bytes());
        header.extend((parts.len() as u64).to_le_bytes());
        header.extend(h.root_sha256.as_bytes());
        Ok(Self {
            dense: h.dense,
            traces: access::evaluate(&series, true)?,
            pack: pack as u64,
            keys: keys as u64,
            root: root as u64,
            answer,
            header,
            halves,
        })
    }

    pub fn page(&self, current: &State) -> Vec<u8> {
        let mut out = self.header.clone();
        out.extend(current.number.to_le_bytes());
        out.push(2);
        for i in 0..2 {
            out.extend([current.masks[i], current.banks[i]]);
        }
        out.resize(4096, 0);
        out
    }

    pub fn answer(&self, missing: u8) -> Witness {
        let mut roles = [0; 5];
        if missing & 1 == 0 {
            roles[0] = 1;
        } else {
            for role in (0..5).filter(|r| missing & (1 << r) == 0).take(3) {
                roles[role] = 1;
            }
        }
        Witness {
            result: Probe::Answers(self.answer.clone()),
            keys: 0,
            roles,
        }
    }

    pub fn files(&self, dir: &Path, state: &State, seen: &mut BTreeSet<(u64, u64)>) -> Result<()> {
        directory(dir, 2)?;
        immutable(&dir.join("ACTIVE"), &self.page(state), seen)?;
        let slots = dir.join("slots");
        directory(&slots, 20)?;
        for (i, half) in self.halves.iter().enumerate() {
            require(state.masks[i] == 0, "overlap schedule: coverage")?;
            for (r, bytes) in half.packs.iter().enumerate() {
                let bit = (state.banks[i] >> r) & 1;
                let live = slots.join(format!("{i}-{r}-{bit}"));
                directory(&slots.join(format!("{i}-{r}-{}", 1 - bit)), 0)?;
                directory(&live, if r < 3 { 3 } else { 1 })?;
                immutable(&live.join(format!("{r}.pack")), bytes, seen)?;
                if r < 3 {
                    immutable(&live.join(format!("{r}.keys")), &half.keys, seen)?;
                    immutable(&live.join(format!("{r}.root")), &half.root, seen)?;
                }
            }
        }
        Ok(())
    }
}
