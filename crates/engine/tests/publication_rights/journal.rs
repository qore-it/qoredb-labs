//! Bounded toy state machine. The only input to reopen is a sealed byte string.

use serde::Serialize;

pub const LIMIT: usize = 8;
const HEADER: usize = 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Claim = 1,
    Joint,
    Put,
    Delete,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: u8,
    pub kind: Kind,
    pub value: u8,
}

impl Request {
    pub const fn new(id: u8, kind: Kind, value: u8) -> Self {
        Self { id, kind, value }
    }

    pub fn encode(self) -> [u8; 3] {
        [self.id, self.kind as u8, self.value]
    }

    fn decode(bytes: &[u8; 3]) -> Result<Self> {
        let kind = match bytes[1] {
            1 => Kind::Claim,
            2 => Kind::Joint,
            3 => Kind::Put,
            4 => Kind::Delete,
            5 => Kind::Restore,
            _ => return Err(Error::Corrupt),
        };
        Ok(Self::new(bytes[0], kind, bytes[2]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Receipt {
    pub id: u8,
    pub position: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Conflict,
    Predicate,
    Stale,
    Unavailable,
    Expiry,
    Full,
    Corrupt,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub range: [Option<u8>; 2],
    pub secondary: Option<u8>,
    pub fresh: Option<u8>,
    pub retired: Option<u8>,
    pub deleted_at: Option<usize>,
}

impl Rows {
    pub fn base() -> Self {
        Self {
            range: [None; 2],
            secondary: None,
            fresh: None,
            retired: Some(99),
            deleted_at: None,
        }
    }

    pub fn apply(&mut self, request: Request, position: usize) -> Result<()> {
        match request.kind {
            Kind::Claim | Kind::Joint => {
                if self.range.iter().any(Option::is_some) {
                    return Err(Error::Predicate);
                }
                let key = usize::from(request.value % 2);
                self.range[key] = Some(request.value);
                if request.kind == Kind::Joint {
                    self.secondary = Some(request.value);
                }
            }
            Kind::Put => self.fresh = Some(request.value),
            Kind::Delete => {
                self.retired = None;
                self.deleted_at = Some(position);
            }
            Kind::Restore => {
                if self.deleted_at.is_none() {
                    return Err(Error::Predicate);
                }
                self.retired = Some(request.value);
                self.deleted_at = None;
            }
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct View {
    pub epoch: u64,
    pub feed: Vec<Request>,
    pub rows: Rows,
    pub frames: usize,
}

impl View {
    fn find(&self, req: Request) -> Result<Option<Receipt>> {
        let Some(index) = self.feed.iter().position(|r| r.id == req.id) else {
            return Ok(None);
        };
        if self.feed[index] != req {
            return Err(Error::Conflict);
        }
        Ok(Some(Receipt {
            id: req.id,
            position: index + 1,
        }))
    }

    fn insert(&mut self, req: Request) -> Result<Receipt> {
        if self.find(req)?.is_some() {
            return Err(Error::Conflict);
        }
        if self.feed.len() >= LIMIT {
            return Err(Error::Full);
        }
        let position = self.feed.len() + 1;
        self.rows.apply(req, position)?;
        self.feed.push(req);
        Ok(Receipt {
            id: req.id,
            position,
        })
    }

    pub fn pin(&self, cut: usize) -> Result<Rows> {
        let mut rows = Rows::base();
        for (i, req) in self
            .feed
            .get(..cut)
            .ok_or(Error::Unavailable)?
            .iter()
            .enumerate()
        {
            rows.apply(*req, i + 1)?;
        }
        Ok(rows)
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Journal(pub Vec<u8>);

impl Journal {
    pub fn reopen(&self) -> Result<View> {
        let mut bytes = self.0.as_slice();
        let mut view = View {
            epoch: 1,
            feed: vec![],
            rows: Rows::base(),
            frames: 0,
        };
        while !bytes.is_empty() {
            let (header, rest) = bytes.split_at_checked(HEADER).ok_or(Error::Corrupt)?;
            let epoch = u64::from_be_bytes(header[..8].try_into().unwrap());
            let prior = u64::from_be_bytes(header[8..16].try_into().unwrap());
            let count = usize::from(header[16]);
            if !(view.epoch..=2).contains(&epoch)
                || prior != view.feed.len() as u64
                || !(1..=2).contains(&count)
            {
                return Err(Error::Corrupt);
            }
            let (body, next) = rest.split_at_checked(3 * count).ok_or(Error::Corrupt)?;
            for raw in body.as_chunks::<3>().0 {
                view.insert(Request::decode(raw)?)
                    .map_err(|_| Error::Corrupt)?;
            }
            view.epoch = epoch;
            view.frames += 1;
            bytes = next;
        }
        Ok(view)
    }

    // Validate on a detached view. A failed second member cannot publish the first.
    pub fn append(&mut self, epoch: u64, batch: &[Request]) -> Result<Vec<Receipt>> {
        self.append_to(self.reopen()?, epoch, batch)
    }

    pub fn append_to(
        &mut self,
        mut view: View,
        epoch: u64,
        batch: &[Request],
    ) -> Result<Vec<Receipt>> {
        if !(view.epoch..=2).contains(&epoch) {
            return Err(Error::Stale);
        }
        if !(1..=2).contains(&batch.len()) {
            return Err(Error::Full);
        }
        let mut replay = vec![];
        for &req in batch {
            if let Some(receipt) = view.find(req)? {
                replay.push(receipt);
            }
        }
        if replay.len() == batch.len() {
            return Ok(replay);
        }
        if !replay.is_empty() {
            return Err(Error::Conflict);
        }
        let mut frame = epoch.to_be_bytes().to_vec();
        frame.extend((view.feed.len() as u64).to_be_bytes());
        frame.push(batch.len() as u8);
        let mut receipts = vec![];
        for &req in batch {
            receipts.push(view.insert(req)?);
            frame.extend(req.encode());
        }
        self.0.extend(frame);
        Ok(receipts)
    }
}
