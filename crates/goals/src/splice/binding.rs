//! A trusted grant is distinct from the caller's requested context.
use super::plan::Access;
use super::{Edit, Index, Seal, verify};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub tenant: u64,
    pub branch: u64,
    pub object: u64,
    pub actor: u64,
    pub policy: u64,
    pub generation: u64,
    pub order: u64,
    pub retry: u64,
    pub predecessor: [u8; 32],
}

#[derive(Clone, Copy, Debug)]
pub struct Grant {
    pub current: Header,
    pub page: u32,
    pub base_bytes: u32,
    pub base: Option<Seal>,
    pub access: Access,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub request: [u8; 32],
    pub root: Seal,
    pub bound: [u8; 32],
}

impl Header {
    pub fn request(self, edits: &[Edit]) -> Result<[u8; 32], String> {
        let mut h = Sha256::new();
        h.update(b"qoredb-splice/request/v1\0");
        for v in [
            self.tenant,
            self.branch,
            self.object,
            self.actor,
            self.policy,
            self.generation,
            self.order,
            self.retry,
        ] {
            h.update(v.to_le_bytes());
        }
        h.update(self.predecessor);
        for edit in edits {
            let len = u32::try_from(edit.insert.len()).map_err(|_| "literal too large")?;
            h.update(edit.at.to_le_bytes());
            h.update(edit.remove.to_le_bytes());
            h.update(len.to_le_bytes());
            h.update(&edit.insert);
        }
        Ok(h.finalize().into())
    }
}

impl Grant {
    pub fn propose(
        &self,
        index: Option<&Index>,
        header: Header,
        edits: &[Edit],
    ) -> Result<Receipt, String> {
        if header != self.current {
            return Err("context differs from the current grant".into());
        }
        let changes = super::shapes(edits)?;
        let independent =
            changes.iter().map(|e| u64::from(e.remove)).sum::<u64>() == u64::from(self.base_bytes);
        let (base, proof) = if independent {
            (None, vec![])
        } else {
            if self.access != Access::Pinned {
                return Err("reuse not permitted".into());
            }
            let idx = index.ok_or("unavailable base")?;
            if idx.page != self.page
                || Some(idx.seal()) != self.base
                || idx.seal().len != self.base_bytes
            {
                return Err("untrusted base or page layout".into());
            }
            (self.base, idx.prove(edits)?)
        };
        let request = header.request(edits)?;
        let root = verify(self.base_bytes, base, self.page, edits, &proof)?;
        let mut h = Sha256::new();
        h.update(b"qoredb-splice/activation/v1\0");
        h.update(request);
        h.update(self.page.to_le_bytes());
        h.update(self.base_bytes.to_le_bytes());
        if let Some(s) = base {
            h.update(s.wire());
        }
        h.update(root.wire());
        Ok(Receipt {
            request,
            root,
            bound: h.finalize().into(),
        })
    }
}

pub fn compare(issuer: &Receipt, owners: &[Receipt]) -> Result<(), String> {
    if owners.len() != 2 || owners.iter().any(|r| r != issuer) {
        return Err("need two matching owner projections".into());
    }
    Ok(())
}
