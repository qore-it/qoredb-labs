use super::*;
use crate::tier::LOCATOR_BYTES;

const EXTERNAL: &[u8; 4] = b"QPX1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Routes {
    pub sealed: Prefix,
    pub external: Option<Prefix>,
}

impl Routes {
    pub fn encode(self) -> Vec<u8> {
        match self.external {
            None => self.sealed.encode(),
            Some(p) => [EXTERNAL.as_slice(), &self.sealed.encode(), &p.encode()].concat(),
        }
    }

    pub fn directory<'a>(self, key: u64, raw: &'a [u8]) -> Result<Directory<'a>> {
        if let Some(e) = self.external
            && key <= e.through
        {
            return Directory::read(raw, key, e);
        }
        let d = Directory::read(raw, key, self.sealed)?;
        if let Some(e) = self.external
            && (d.first <= e.through
                || d.prefix.partitions <= e.partitions
                || d.prefix.bytes <= e.bytes)
        {
            return Err(Error::Corrupt("range crosses external route"));
        }
        Ok(d)
    }
}

pub(super) fn marker(meta: &impl ReadableTable<u8, &'static [u8]>) -> Result<Option<Routes>> {
    let Some(value) = meta.get(LAYOUT_KEY).storage()? else {
        return Ok(None);
    };
    let raw = value.value();
    if raw == TWO_UNIT_LAYOUT {
        return Ok(None);
    }
    if raw.starts_with(format::MAGIC) {
        return Ok(Some(Routes {
            sealed: Prefix::decode(raw)?,
            external: None,
        }));
    }
    let data = raw
        .strip_prefix(EXTERNAL)
        .ok_or(Error::Unsupported("unknown frame layout"))?;
    if data.len() != 152 {
        return Err(Error::Corrupt("invalid tier marker size"));
    }
    let sealed = Prefix::decode(&data[..76])?;
    let p = Prefix::decode(&data[76..])?;
    if sealed.id != p.id
        || sealed.through < p.through
        || sealed.partitions < p.partitions
        || sealed.bytes < p.bytes
        || (sealed.through == p.through) != (sealed.partitions == p.partitions)
        || (sealed.through == p.through) != (sealed.bytes == p.bytes)
    {
        return Err(Error::Corrupt("invalid external prefix"));
    }
    Ok(Some(Routes {
        sealed,
        external: Some(p),
    }))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierInfo {
    pub store_id: StoreId,
    pub head: u64,
    pub sealed_through: u64,
    pub sealed_partitions: u64,
    pub through: u64,
    pub partitions: u64,
    pub frame_bytes: u64,
    pub directory_bytes: u64,
    pub file_bytes: u64,
    pub locator_bytes: u64,
}

pub(crate) fn tier_info(db: &impl ReadableDatabase) -> Result<TierInfo> {
    let read = db.begin_read().storage()?;
    let info = schema::read_info(&read)?;
    let routes = marker(&read.open_table(METADATA).storage()?)?;
    let empty = Prefix::empty(info.store_id);
    let sealed = routes.map_or(empty, |p| p.sealed);
    let p = routes.and_then(|p| p.external).unwrap_or(empty);
    if sealed.id != info.store_id
        || sealed.through > info.head
        || sealed.bytes > info.stored_frame_bytes
    {
        return Err(Error::Corrupt("tier marker and store disagree"));
    }
    let directory_bytes = p.directory_bytes()?;
    Ok(TierInfo {
        store_id: p.id,
        head: info.head,
        sealed_through: sealed.through,
        sealed_partitions: sealed.partitions,
        through: p.through,
        partitions: p.partitions,
        frame_bytes: p.bytes,
        directory_bytes,
        file_bytes: p
            .bytes
            .checked_add(directory_bytes)
            .ok_or(Error::Corrupt("tier bytes overflow"))?,
        locator_bytes: p
            .partitions
            .checked_mul(LOCATOR_BYTES as u64)
            .ok_or(Error::Corrupt("locator count overflow"))?,
    })
}
