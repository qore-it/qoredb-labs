//! One trusted target reader per recheck. No paths or expected digests on the wire.
use super::*;
use std::{net::Shutdown, os::unix::net::UnixStream, time::Duration};

const HEADER: usize = 80;
const REQUEST: usize = 45;
const MAX_FILES: u32 = 4096 * 2;
const FILE_TAG: &[u8] = b"QoreDB/file/v1";
const FLOW_TAG: &[u8] = b"QoreDB/flow/v1";

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DomainFlowMode {
    Raw,
    Digest,
}

#[derive(Debug, Serialize)]
pub struct DomainWire {
    pub mode: DomainFlowMode,
    pub nonce: [u8; 16],
    pub requests: u32,
    pub request_bytes: u64,
    pub reply_bytes: u64,
    pub media_bytes: u64,
    pub transcript: Hash,
    pub elapsed_us: u64,
}

fn answer(header: &[u8; HEADER], request: &[u8; REQUEST], digest: Hash) -> Hash {
    let mut hash = Sha256::new();
    hash.update(FILE_TAG);
    hash.update(header);
    hash.update(request);
    hash.update(digest);
    hash.finalize().into()
}

fn begin(header: &[u8; HEADER], slots: [&Tier; 2]) -> Result<Sha256> {
    let mut hash = Sha256::new();
    hash.update(FLOW_TAG);
    hash.update(header);
    for slot in slots {
        let meta = slot.0.files.dir.metadata().storage()?;
        hash.update(meta.dev().to_be_bytes());
        hash.update(meta.ino().to_be_bytes());
    }
    Ok(hash)
}

fn read_body(
    input: &mut impl Read,
    len: usize,
    mut accept: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let mut buf = [0; 32 * 1024];
    let mut remaining = len;
    while remaining > 0 {
        let size = remaining.min(buf.len());
        input.read_exact(&mut buf[..size]).storage()?;
        accept(&buf[..size])?;
        remaining -= size;
    }
    Ok(())
}

pub(crate) struct Session {
    peer: UnixStream,
    start: Instant,
    header: [u8; HEADER],
    mode: DomainFlowMode,
    hash: Sha256,
    count: u32,
    bytes: u64,
    replies: u64,
}

impl Session {
    pub(crate) fn start(
        media: &Media,
        target: usize,
        held: usize,
        after: u64,
        mode: DomainFlowMode,
        mut peer: UnixStream,
    ) -> Result<Self> {
        let start = Instant::now();
        let directory = media
            .directory
            .as_ref()
            .ok_or(Error::Invalid("missing reader generation"))?;
        let mut header = [0; HEADER];
        header[..4].copy_from_slice(b"QTF1");
        header[4] = u8::from(mode == DomainFlowMode::Digest);
        header[5] = target as u8;
        header[6] = held as u8;
        header[8..24].copy_from_slice(&media.index.layout.store_id.0);
        header[24..56].copy_from_slice(&directory.generation);
        File::open("/dev/urandom")?.read_exact(&mut header[56..72])?;
        header[72..].copy_from_slice(&after.to_be_bytes());
        let timeout = Some(Duration::from_secs(30));
        peer.set_read_timeout(timeout).storage()?;
        peer.set_write_timeout(timeout).storage()?;
        peer.write_all(&header).storage()?;
        Ok(Self {
            peer,
            start,
            header,
            mode,
            hash: begin(
                &header,
                [media.member(2 * target)?, media.member(2 * target + 1)?],
            )?,
            count: 0,
            bytes: 0,
            replies: 0,
        })
    }

    pub(super) fn verify(
        &mut self,
        id: &Hash,
        slot: usize,
        length: usize,
        expected: Hash,
    ) -> Result<()> {
        if self.count >= MAX_FILES
            || slot / 2 != self.header[5] as usize
            || !(1..=EXTENT_BYTES).contains(&length)
        {
            return Err(Error::Corrupt("invalid target file request"));
        }
        let mut request = [0; REQUEST];
        request[..4].copy_from_slice(&self.count.to_be_bytes());
        request[4] = slot as u8;
        request[5..13].copy_from_slice(&(length as u64).to_be_bytes());
        request[13..].copy_from_slice(id);
        self.peer.write_all(&request).storage()?;
        self.hash.update(request);
        let correct = match self.mode {
            DomainFlowMode::Raw => {
                let mut digest = Sha256::new();
                read_body(&mut self.peer, length, |chunk| {
                    self.hash.update(chunk);
                    digest.update(chunk);
                    Ok(())
                })?;
                self.replies += length as u64;
                digest.finalize().as_slice() == expected
            }
            DomainFlowMode::Digest => {
                let mut reply = [0; 32];
                self.peer.read_exact(&mut reply).storage()?;
                self.hash.update(reply);
                self.replies += 32;
                reply == answer(&self.header, &request, expected)
            }
        };
        if !correct {
            return Err(Error::Corrupt("target reader rejected previous file"));
        }
        self.count += 1;
        self.bytes += length as u64;
        Ok(())
    }

    pub(crate) fn finish(mut self, prefix: &DomainPrefix) -> Result<DomainWire> {
        self.peer.shutdown(Shutdown::Write).storage()?;
        let mut transcript = [0; 32];
        self.peer.read_exact(&mut transcript).storage()?;
        if transcript != self.hash.finalize().as_slice()
            || self.peer.read(&mut [0]).storage()? != 0
            || self.count == 0
            || u64::from(self.count) != prefix.files
            || self.bytes != prefix.read_bytes
        {
            return Err(Error::Corrupt("incomplete target reader transcript"));
        }
        Ok(DomainWire {
            mode: self.mode,
            nonce: self.header[56..72].try_into().expect("nonce"),
            requests: self.count,
            request_bytes: HEADER as u64 + u64::from(self.count) * REQUEST as u64,
            reply_bytes: self.replies + 32,
            media_bytes: self.bytes,
            transcript,
            elapsed_us: self.start.elapsed().as_micros() as u64,
        })
    }
}

impl DomainFlowMode {
    /// Single-use local worker. The caller supplies the two trusted target directories.
    pub fn serve(
        self,
        root: &Path,
        target: usize,
        mut input: impl Read,
        mut output: impl Write,
    ) -> Result<()> {
        let mut header = [0; HEADER];
        input.read_exact(&mut header).storage()?;
        if &header[..4] != b"QTF1"
            || header[4] != u8::from(self == Self::Digest)
            || target >= 4
            || header[5] as usize != target
            || header[6] >= 4
            || header[6] == header[5]
            || header[7] != 0
            || header[72..] == [0; 8]
        {
            return Err(Error::Invalid("invalid target reader session"));
        }
        let left = Tier::open(&root.join(format!("slot-{}", 2 * target)))?;
        let right = Tier::open(&root.join(format!("slot-{}", 2 * target + 1)))?;
        let mut transcript = begin(&header, [&left, &right])?;
        let mut count = 0u32;
        let mut request = [0; REQUEST];
        while input.read(&mut request[..1]).storage()? != 0 {
            input.read_exact(&mut request[1..]).storage()?;
            let slot = request[4] as usize;
            let len = u64::from_be_bytes(request[5..13].try_into().expect("length"));
            if count >= MAX_FILES
                || request[..4] != count.to_be_bytes()
                || slot / 2 != target
                || !(1..=EXTENT_BYTES as u64).contains(&len)
            {
                return Err(Error::Invalid("invalid target reader file"));
            }
            let name = format!("{}.qex", hex(&request[13..]));
            let member = if slot.is_multiple_of(2) {
                &left
            } else {
                &right
            };
            member.check_binding()?;
            let mut file = member.named_file(&name, len as usize)?;
            let id = identity(&file)?;
            transcript.update(request);
            let mut digest = Sha256::new();
            read_body(&mut file, len as usize, |chunk| {
                if self == Self::Digest {
                    digest.update(chunk);
                } else {
                    transcript.update(chunk);
                    output.write_all(chunk).storage()?;
                }
                Ok(())
            })?;
            member.unchanged(&name, Some(id))?;
            if self == Self::Digest {
                let reply = answer(&header, &request, digest.finalize().into());
                transcript.update(reply);
                output.write_all(&reply).storage()?;
            }
            output.flush().storage()?;
            count += 1;
        }
        if count == 0 {
            return Err(Error::Invalid("empty target reader session"));
        }
        left.check_binding()?;
        right.check_binding()?;
        output.write_all(&transcript.finalize()).storage()?;
        output.flush().storage()
    }
}
