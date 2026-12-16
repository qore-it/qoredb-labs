use super::*;
use std::fmt::Write as _;

pub(crate) const LOCATOR_BYTES: usize = 76;
const MAX_BYTES: usize = frame::MAX_STORED_BYTES + 80 + 4 * crate::partition::MAX_ROWS;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodePlacement {
    #[default]
    Digest,
    Cycle,
    Balanced,
    Online,
    Window,
}

impl CodePlacement {
    pub(crate) fn limit(self) -> u64 {
        match self {
            Self::Online => 1,
            Self::Window => 9,
            _ => 0,
        }
    }

    pub(crate) fn slot(self, selection: u8, group: usize) -> usize {
        if self.limit() == 0 {
            Locator::bucket_slot(selection, group)
        } else {
            2 * group + usize::from((selection >> group) & 1)
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct Locator {
    pub(super) len: usize,
    pub(super) digest: [u8; 32],
    pub(crate) route: Option<(CodePlacement, u8)>,
    pub(crate) extent: Option<ExtentSpan>,
}

impl Locator {
    pub fn len(self) -> usize {
        self.len
    }

    pub fn new(bytes: &[u8]) -> Self {
        Self {
            len: bytes.len(),
            digest: Sha256::digest(bytes).into(),
            route: None,
            extent: None,
        }
    }

    pub(super) fn content(self) -> Self {
        Self {
            route: None,
            extent: None,
            ..self
        }
    }

    pub fn encode(self) -> [u8; LOCATOR_BYTES] {
        let mut buf = [0; LOCATOR_BYTES];
        buf[4..12].copy_from_slice(&(self.len as u64).to_be_bytes());
        let magic = match self.route {
            None => b"QXL1",
            Some((mode, bucket)) => {
                buf[4] = bucket;
                match mode {
                    CodePlacement::Cycle => b"QXC1",
                    CodePlacement::Balanced => b"QXB1",
                    CodePlacement::Online => b"QXO1",
                    CodePlacement::Window => b"QXW1",
                    CodePlacement::Digest => unreachable!("digest placement has no bucket"),
                }
            }
        };
        buf[..4].copy_from_slice(magic);
        buf[12..44].copy_from_slice(&self.digest);
        let hash = Sha256::digest(&buf[..44]);
        buf[44..].copy_from_slice(&hash);
        buf
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != LOCATOR_BYTES || Sha256::digest(&bytes[..44]).as_slice() != &bytes[44..] {
            return Err(Error::Corrupt("invalid tier locator"));
        }
        let mut raw: [u8; 8] = bytes[4..12].try_into().expect("locator length");
        let route = match &bytes[..4] {
            b"QXL1" => None,
            b"QXO1" if raw[0] < 16 => Some((CodePlacement::Online, std::mem::take(&mut raw[0]))),
            b"QXW1" if raw[0] >> 4 < 9 => {
                Some((CodePlacement::Window, std::mem::take(&mut raw[0])))
            }
            b"QXC1" | b"QXB1" if raw[0] < 8 => {
                let mode = if bytes.starts_with(b"QXC1") {
                    CodePlacement::Cycle
                } else {
                    CodePlacement::Balanced
                };
                Some((mode, std::mem::take(&mut raw[0])))
            }
            _ => return Err(Error::Corrupt("invalid tier locator")),
        };
        let len = u64::from_be_bytes(raw);
        if !(1..=MAX_BYTES as u64).contains(&len) {
            return Err(Error::Corrupt("tier range length out of bounds"));
        }
        Ok(Self {
            len: len as usize,
            digest: bytes[12..44].try_into().expect("locator digest"),
            route,
            extent: None,
        })
    }

    pub(super) fn name(self) -> String {
        let mut name = String::with_capacity(68);
        for b in self.digest {
            write!(name, "{b:02x}").expect("string");
        }
        name.push_str(".qpk");
        name
    }

    pub(crate) fn bucket_slot(bucket: u8, group: usize) -> usize {
        let bit = if group == 3 {
            bucket.count_ones() as usize & 1
        } else {
            usize::from(bucket >> group) & 1
        };
        2 * group + bit
    }
}

impl Tier {
    pub(crate) fn coded(&self) -> bool {
        #[cfg(feature = "domain-trial")]
        if self.domains().is_some() {
            return true;
        }
        self.pool().is_some_and(|p| p.coded())
    }

    pub(crate) fn placement(&self) -> CodePlacement {
        self.0.placement
    }

    pub(crate) fn set_placement(&mut self, placement: CodePlacement) {
        self.0 = Arc::new(Handle {
            placement,
            ..(*self.0).clone()
        });
    }
}
