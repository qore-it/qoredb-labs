use super::*;

pub(super) type Notice = [u8; 104];

struct Writer(Vec<u8>);
impl std::io::Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > BODY_LIMIT - self.0.len() {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

enum Body {
    Flat(Vec<u8>),
    Compact {
        prefix: Vec<u8>,
        slices: indexed::Slices,
        len: usize,
    },
}

impl Body {
    fn len(&self) -> usize {
        match self {
            Self::Flat(bytes) => bytes.len(),
            Self::Compact { len, .. } => *len,
        }
    }

    fn copy(&self) -> Result<Vec<u8>> {
        match self {
            Self::Flat(bytes) => Ok(bytes.clone()),
            Self::Compact {
                prefix,
                slices,
                len,
            } => {
                let mut bytes = Vec::with_capacity(*len);
                bytes.extend_from_slice(prefix);
                slices.append_data(&mut bytes);
                if bytes.len() != *len {
                    return Err(Failure::Corrupt);
                }
                Ok(bytes)
            }
        }
    }
}

struct Active {
    notices: [Notice; 3],
    body: Body,
    pending: u8,
    sent: u8,
    decoded: u8,
    cancelled: bool,
}

pub(super) struct Source {
    session: u64,
    sequence: u64,
    active: Option<Active>,
}

impl Source {
    pub(super) fn new() -> Result<Self> {
        static LAST: Mutex<u64> = Mutex::new(0);
        let mut session = LAST.lock().map_err(|_| Failure::Unavailable)?;
        *session = session.checked_add(1).ok_or(Failure::Limit)?;
        Ok(Self {
            session: *session,
            sequence: 0,
            active: None,
        })
    }

    pub(super) fn available(&self) -> Result<()> {
        if self.active.is_some() {
            Err(Failure::Unavailable)
        } else {
            Ok(())
        }
    }

    pub(super) fn next(&mut self) -> Result<Transfer> {
        self.available()?;
        self.sequence = self.sequence.checked_add(1).ok_or(Failure::Limit)?;
        Ok(Transfer {
            session: self.session,
            sequence: self.sequence,
            digest: [0; 32],
            body_sha256: None,
            body_bytes: 0,
            copied: 0,
            requested: 0,
            retired: 0,
            before_ns: 0,
            after_ns: 0,
        })
    }

    pub(super) fn stage(&mut self, p: &Packet) -> Result<(Transfer, [Notice; 3])> {
        let mut trace = self.next()?;
        let Call::Offer(_, CutMode::InlineSeal, inputs) = &p.call else {
            return Err(Failure::Invalid);
        };
        if inputs.is_empty() || inputs.len() > MAX_TAIL as usize {
            return Err(Failure::Limit);
        }
        let mut body = Writer(Vec::with_capacity(BODY_LIMIT));
        serde_json::to_writer(&mut body, &p.call).map_err(|_| Failure::Limit)?;
        let bytes = body.0;
        let hash: [u8; 32] = Sha256::digest(&bytes).into();
        let mut notices = [[0; 104]; 3];
        for (id, notice) in notices.iter_mut().enumerate() {
            notice[..64].copy_from_slice(&compact::header(
                p,
                id as u8,
                self.session,
                self.sequence,
                3,
            )?);
            notice[64..72].copy_from_slice(&(bytes.len() as u64).to_be_bytes());
            notice[72..].copy_from_slice(&hash);
        }
        trace.body_bytes = bytes.len();
        trace.body_sha256 = Some(hash);
        self.active = Some(Active {
            notices,
            body: Body::Flat(bytes),
            pending: 7,
            sent: 0,
            decoded: 0,
            cancelled: false,
        });
        Ok((trace, notices))
    }

    pub(super) fn stage_slices(&mut self, p: &Packet) -> Result<(Transfer, [Notice; 3])> {
        let mut trace = self.next()?;
        let Call::Slices(head, slices) = &p.call else {
            return Err(Failure::Invalid);
        };
        let (prefix, len, hash) = slices.compact_bind(head)?;
        if len == 0 || len > BODY_LIMIT {
            return Err(Failure::Limit);
        }
        let mut notices = [[0; 104]; 3];
        for (id, notice) in notices.iter_mut().enumerate() {
            notice[..64].copy_from_slice(&compact::header(
                p,
                id as u8,
                self.session,
                self.sequence,
                3,
            )?);
            notice[64..72].copy_from_slice(&(len as u64).to_be_bytes());
            notice[72..].copy_from_slice(&hash);
        }
        trace.body_bytes = len;
        trace.body_sha256 = Some(hash);
        self.active = Some(Active {
            notices,
            body: Body::Compact {
                prefix,
                slices: (**slices).clone(),
                len,
            },
            pending: 7,
            sent: 0,
            decoded: 0,
            cancelled: false,
        });
        Ok((trace, notices))
    }

    fn live(&mut self, header: &Notice) -> Result<(&mut Active, u8)> {
        let a = self.active.as_mut().ok_or(Failure::Stale)?;
        let member = header[5] as usize;
        let mut notice = *header;
        notice[4] = 3;
        if a.notices.get(member) != Some(&notice) || a.pending & (1 << member) == 0 {
            return Err(Failure::Stale);
        }
        Ok((a, 1 << member))
    }

    pub(super) fn copy(&mut self, request: &Notice) -> Result<(Notice, Vec<u8>)> {
        let (a, bit) = self.live(request)?;
        if a.cancelled
            || a.sent & bit != 0
            || !matches!(request[4], 3 | 4)
            || (bit == 1 && matches!(a.body, Body::Compact { .. }))
        {
            return Err(Failure::Stale);
        }
        let mut data = *request;
        data[4] = 5;
        let bytes = a.body.copy()?;
        a.sent |= bit;
        Ok((data, bytes))
    }

    pub(super) fn local(&mut self, notice: &Notice, head: &Head) -> Result<(Notice, Packet)> {
        let (a, bit) = self.live(notice)?;
        if bit != 1 || a.cancelled || a.sent & bit != 0 || notice[4] != 3 {
            return Err(Failure::Stale);
        }
        let Body::Compact {
            prefix,
            slices,
            len,
        } = &a.body
        else {
            return Err(Failure::Invalid);
        };
        let (expected, size, hash) = slices.compact_bind(head)?;
        if expected != *prefix || size != *len || hash != notice[72..] {
            return Err(Failure::Corrupt);
        }
        let mut addressed = [0; 64];
        addressed.copy_from_slice(&notice[..64]);
        addressed[4] = 1;
        let mut packet = compact::inspect(&addressed)?;
        packet.call = Call::Slices(head.clone(), Box::new(slices.clone()));
        a.sent |= bit;
        a.decoded |= bit;
        let mut shared = *notice;
        shared[4] = 6;
        Ok((shared, packet))
    }

    pub(super) fn receive(&mut self, header: &Notice, bytes: &[u8]) -> Result<Packet> {
        let (a, bit) = self.live(header)?;
        if a.cancelled || header[4] != 5 || a.sent & bit == 0 || a.decoded & bit != 0 {
            return Err(Failure::Stale);
        }
        if bytes.len() != a.body.len() || Sha256::digest(bytes)[..] != header[72..] {
            return Err(Failure::Corrupt);
        }
        let mut addressed = [0; 64];
        addressed.copy_from_slice(&header[..64]);
        addressed[4] = 1;
        let mut packet = compact::inspect(&addressed)?;
        packet.call = match &a.body {
            Body::Flat(_) => serde_json::from_slice(bytes).map_err(|_| Failure::Corrupt)?,
            Body::Compact { .. } => {
                let (head, slices) = indexed::Slices::decode_compact(bytes)?;
                Call::Slices(head, Box::new(slices))
            }
        };
        a.decoded |= bit;
        Ok(packet)
    }

    pub(super) fn cancel(&mut self) {
        if let Some(a) = &mut self.active {
            a.cancelled = true;
        }
    }

    // Resident joins every admitted job before returning an error.
    pub(super) fn abort_completed(&mut self) -> Result<()> {
        self.cancel();
        if let Some(a) = &self.active {
            let pending = a.pending;
            for (id, notice) in a.notices.into_iter().enumerate() {
                if pending & (1 << id) != 0 {
                    self.retire(&notice, false)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn retire(&mut self, notice: &Notice, delivered: bool) -> Result<()> {
        let (a, bit) = self.live(notice)?;
        if notice[4] != 3
            || (!a.cancelled
                && (delivered != (a.decoded & bit != 0) || a.sent & bit != a.decoded & bit))
        {
            return Err(Failure::Stale);
        }
        a.pending &= !bit;
        if a.pending == 0 {
            self.active = None;
        }
        Ok(())
    }
}
