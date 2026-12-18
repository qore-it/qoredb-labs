use super::*;
use custody::{Built, authenticate};
use selection::{inspect, sync, write};

pub(super) struct Candidate {
    i: usize,
    r: usize,
    built: Built,
    keys: Option<Vec<u8>>,
    next: Selection,
}

pub(super) struct Staged {
    i: usize,
    r: usize,
    root: Vec<u8>,
    pub next: Selection,
    pub bill: Bill,
}

pub(super) struct Ready {
    pub watch: alarm::Watch,
    pub pack: Holder,
    pub keys: Option<Holder>,
    pub alignment: Option<Alignment>,
}

impl Ready {
    pub fn check(&self) -> Result<()> {
        self.watch.check()?;
        self.pack.check()?;
        if let Some(index) = &self.keys {
            index.check()?;
        }
        self.watch.check()
    }
}

impl Candidate {
    pub fn rebuild(live: &Live, i: usize, r: usize) -> Result<Self> {
        let s = &live.binding;
        let next = live.selected.next(i, r)?;
        let source = Location::bank(&s.alarm.path, i, live.selected.banks[i]);
        let built = s.reconstruct(i, r, source)?;
        let keys = if r < K {
            let (parts, _, size) = s.layout(i, built.root())?;
            let bytes = s.chain.volumes[i].index.readback(size)?;
            authenticate(&parts, K + 2, &bytes)?;
            Some(bytes)
        } else {
            None
        };
        Ok(Self {
            i,
            r,
            built,
            keys,
            next,
        })
    }
    pub fn stage(self, dir: &Path) -> Result<Staged> {
        let Self {
            i,
            r,
            built,
            keys,
            next,
        } = self;
        let to = next.role(&dir.join("slots"), i, r);
        require(inspect(&to, r)?.is_empty())?;
        let file = to.join(format!("{r}.pack"));
        write(&file, built.bytes())?;
        if let Some(bytes) = &keys {
            write(&to.join(format!("{r}.keys")), bytes)?;
            write(&to.join(format!("{r}.root")), built.root())?;
        }
        sync(&to)?;
        let m = disk(file.symlink_metadata())?;
        next.stage(dir)?;
        let bill = Bill {
            donors: built.donors(),
            pack: built.bytes().len(),
            table: keys.as_ref().map_or(0, Vec::len),
            root: built.root_bytes(),
            staged: [m.dev(), m.ino()],
            retired: 0,
        };
        Ok(Staged {
            i,
            r,
            root: built.root().to_vec(),
            next,
            bill,
        })
    }
}

impl Staged {
    pub fn check_pending(&self, dir: &Path) -> Result<()> {
        let (_, _, bytes) = checked(&dir.join("NEXT"), PAGE)?;
        require(bytes == self.next.page())
    }

    pub fn verify(&self, live: &Live, hook: &mut impl FnMut(Edge) -> bool) -> Result<Ready> {
        let s = &live.binding;
        let (i, r) = (self.i, self.r);
        require(live.selected.next(i, r)? == self.next)?;
        let watch = s.alarm.standby(i, self.next.banks[i], self.next.masks[i])?;
        let dir = self.next.role(&s.alarm.path, i, r);
        let (parts, len, key_bytes) = s.layout(i, &self.root)?;
        let mut alignment = s.chain.volumes[i].alignment;
        let open = |suffix: &str, n, a: &mut Option<Alignment>| {
            Holder::attach(dir.join(format!("{r}.{suffix}")), r, n, a, s.direct)
        };
        let pack = open("pack", len, &mut alignment)?;
        require(pack.identity()? == self.bill.staged)?;
        let bytes = pack.observe(len, || signal(hook, Edge::Reading))?;
        authenticate(&parts, r, &bytes)?;
        let keys = if r < K {
            let (_, _, root) = checked(&dir.join(format!("{r}.root")), self.root.len())?;
            require(root == self.root)?;
            let keys = open("keys", key_bytes, &mut alignment)?;
            authenticate(&parts, K + 2, &keys.readback(key_bytes)?)?;
            Some(keys)
        } else {
            None
        };
        let proof = Ready {
            pack,
            keys,
            watch,
            alignment,
        };
        proof.check()?;
        signal(hook, Edge::Checked)?;
        proof.check()?;
        Ok(proof)
    }
}
