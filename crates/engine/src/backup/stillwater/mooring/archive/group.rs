use super::super::rows::Row;
use super::{BAD, Batch, CELLS, CURSOR, Image, Overlay, Tip, decode, digest, encoded, ensure};
use crate::{RecoveryMode, Result, begin_write, error::StorageResult};
use redb::{ReadableDatabase, ReadableTable, ReadableTableMetadata};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

impl Overlay {
    pub fn apply_group(&mut self, images: &[Image]) -> Result<()> {
        ensure(matches!(images.len(), 1..=4), BAD)?;
        let expected_n = self.cursor.n.checked_add(images.len() as u64).ok_or(BAD)?;
        let mut prior = self.cursor.clone();
        let mut final_rows: BTreeMap<String, Row> = BTreeMap::new();
        for image in images {
            ensure(image.tip.base == self.cursor.base, BAD)?;
            ensure(image.tip.n == prior.n.checked_add(1).ok_or(BAD)?, BAD)?;
            ensure(
                image.body.len() <= super::MAX && digest(&image.body) == image.tip.hash,
                BAD,
            )?;
            let batch: Batch = decode(&image.body)?;
            ensure(batch.prior == prior && !batch.rows.is_empty(), BAD)?;
            for row in batch.rows {
                final_rows.insert(row.key(), row);
            }
            prior = image.tip.clone();
        }
        ensure(prior.n == expected_n, BAD)?;
        let last = prior;

        let mut rows = Vec::with_capacity(final_rows.len());
        for (key, row) in final_rows {
            rows.push((key, encoded(&row)?));
        }

        let tx = begin_write(&self.db, RecoveryMode::Scan)?;
        {
            let header = tx.open_table(CURSOR).storage()?;
            let (tip, len): (Tip, u64) = decode(header.get(0).storage()?.ok_or(BAD)?.value())?;
            ensure(tip == self.cursor && len == self.rows, BAD)?;
        }
        let count = {
            let mut table = tx.open_table(CELLS).storage()?;
            ensure(table.len().storage()? == self.rows, BAD)?;
            for (key, bytes) in &rows {
                table.insert(key.as_str(), bytes.as_slice()).storage()?;
            }
            table.len().storage()?
        };
        let header = encoded(&(last.clone(), count))?;
        tx.open_table(CURSOR)
            .storage()?
            .insert(0, header.as_slice())
            .storage()?;
        tx.commit().storage()?;

        let read = self.db.begin_read().storage()?;
        let cells = read.open_table(CELLS).storage()?;
        ensure(cells.len().storage()? == count, BAD)?;
        for (key, bytes) in &rows {
            ensure(
                cells.get(key.as_str()).storage()?.ok_or(BAD)?.value() == bytes.as_slice(),
                BAD,
            )?;
        }
        let meta = read.open_table(CURSOR).storage()?;
        let entry = meta.get(0).storage()?.ok_or(BAD)?;
        ensure(entry.value() == header.as_slice(), BAD)?;
        let (tip, len): (Tip, u64) = decode(entry.value())?;
        ensure(
            tip == last && len == count && cells.len().storage()? == len,
            BAD,
        )?;
        self.cursor = last;
        self.rows = count;
        Ok(())
    }
}
