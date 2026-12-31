//! Stable logical replay; named consumers advance only on explicit ACK.
use super::{
    Cursor, Decision, Engine, Error, MAX_REPLY, Result, add,
    catalog::{self, Changes, Index, Session},
    id,
    read::page_size,
};

#[derive(Clone, Debug)]
pub struct Delivery {
    consumer: String,
    start: Cursor,
    end: Cursor,
    rows: Vec<Decision>,
}

impl Delivery {
    pub fn items(&self) -> &[Decision] {
        &self.rows
    }
    pub fn cursor(&self) -> Cursor {
        self.end
    }
}

impl Session<'_> {
    fn page(&mut self, cursor: Cursor, limit: usize) -> Result<Vec<Decision>> {
        page_size(limit)?;
        if cursor.store_id != self.head.domain || cursor.after > self.head.positions {
            return Err(Error::Invalid("foreign or future cursor"));
        }
        let mut after = cursor.after;
        let mut rows = Vec::new();
        let mut size = 0;
        while after < self.head.positions && rows.len() < limit {
            let address = self.address(after + 1)?;
            let offset = (after + 1 - address.info.first) as usize;
            for row in self.load(&address)?.into_iter().skip(offset) {
                if row.position != after + 1 {
                    return Err(Error::Corrupt("replay gap"));
                }
                size += serde_json::to_vec(&row)?.len();
                if rows.len() == limit || size > MAX_REPLY {
                    return Ok(rows);
                }
                after = row.position;
                rows.push(row);
            }
        }
        Ok(rows)
    }
    fn consumer(&mut self, name: &str) -> Result<Cursor> {
        id(name)?;
        let after = self
            .fetch::<u64>(Index::State, &catalog::named(b'C', name))?
            .ok_or(Error::Invalid("unknown consumer"))?;
        if after > self.head.positions {
            return Err(Error::Corrupt("consumer beyond head"));
        }
        Ok(Cursor {
            store_id: self.head.domain,
            after,
        })
    }
}

impl Engine {
    pub fn beginning(&self) -> Result<Cursor> {
        self.healthy()?;
        Ok(Cursor {
            store_id: self.head.domain,
            after: 0,
        })
    }
    /// All decisions in domain order, including non-writes. Resume after
    /// the last returned position. Each returned transaction is whole.
    pub fn replay(&mut self, cursor: Cursor, limit: usize) -> Result<Vec<Decision>> {
        self.run(|s| s.page(cursor, limit))
    }
    /// Start at the beginning, or resume an existing durable consumer.
    pub fn subscribe(&mut self, name: &str) -> Result<Cursor> {
        id(name)?;
        self.run(|s| {
            let key = catalog::named(b'C', name);
            if s.fetch::<u64>(Index::State, &key)?.is_some() {
                return s.consumer(name);
            }
            s.head.consumers = add(s.head.consumers, 1)?;
            s.apply(
                Index::State,
                &Changes::from([(key, serde_json::to_vec(&0u64)?)]),
            )?;
            Ok(Cursor {
                store_id: s.head.domain,
                after: 0,
            })
        })
    }
    pub fn deliver(&mut self, name: &str, limit: usize) -> Result<Delivery> {
        self.run(|s| {
            let start = s.consumer(name)?;
            let rows = s.page(start, limit)?;
            let end = Cursor {
                after: rows.last().map_or(start.after, |d| d.position),
                ..start
            };
            Ok(Delivery {
                consumer: name.into(),
                start,
                end,
                rows,
            })
        })
    }
    /// Compare and advance. A duplicate ACK is harmless; an older,
    /// differently sized delivery cannot rewind or skip a position.
    pub fn acknowledge(&mut self, delivery: &Delivery) -> Result<Cursor> {
        self.run(|s| {
            let cursor = s.consumer(&delivery.consumer)?;
            if cursor == delivery.end {
                return Ok(cursor);
            }
            if cursor != delivery.start || delivery.end.after > s.head.positions {
                return Err(Error::Invalid("out-of-order delivery"));
            }
            let key = catalog::named(b'C', &delivery.consumer);
            s.apply(
                Index::State,
                &Changes::from([(key, serde_json::to_vec(&delivery.end.after)?)]),
            )?;
            Ok(delivery.end)
        })
    }
}
