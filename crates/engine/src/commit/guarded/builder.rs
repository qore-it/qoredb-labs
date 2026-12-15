use super::{Condition, TransactionOutcome, TransactionRequest, predicates};
use crate::types::validate_id;
use crate::{
    Cut, Error, MAX_MUTATIONS, Mutation, PageLimits, RangePage, RangeQuery, Result, SearchOptions,
    SearchPage, Selector, Store, Version,
};

/// A detached reads-before-writes transaction. No writer lock is held while
/// the application decides what to write.
#[derive(Clone, Debug)]
pub struct OptimisticTransaction {
    base: Cut,
    request: TransactionRequest,
}

impl Store {
    pub fn begin_transaction(&self, id: impl Into<String>) -> Result<OptimisticTransaction> {
        self.require_ordinary()?;
        let request_id = id.into();
        validate_id(&request_id)?;
        Ok(OptimisticTransaction {
            base: self.pin(None)?,
            request: TransactionRequest {
                request_id,
                conditions: Vec::new(),
                mutations: Vec::new(),
            },
        })
    }
}

impl OptimisticTransaction {
    pub fn base(&self) -> Cut {
        self.base
    }

    pub fn request(&self) -> &TransactionRequest {
        &self.request
    }

    fn reading(&self, store: &Store) -> Result<()> {
        store.require_ordinary()?;
        if !self.request.mutations.is_empty() {
            return Err(Error::Invalid("transaction reads must precede writes"));
        }
        Ok(())
    }

    pub fn require(&mut self, condition: Condition) -> Result<()> {
        predicates::validate(std::slice::from_ref(&condition))?;
        if !self.request.conditions.contains(&condition) {
            if self.request.conditions.len() == MAX_MUTATIONS {
                return Err(Error::Limit("transaction exceeds 256 conditions"));
            }
            self.request.conditions.push(condition);
        }
        Ok(())
    }

    pub fn point(
        &mut self,
        store: &Store,
        entity: &str,
        selector: Selector,
    ) -> Result<Option<Version>> {
        self.reading(store)?;
        let value = store.point(self.base, entity, selector)?;
        self.require(Condition::Unchanged {
            entity: entity.to_owned(),
        })?;
        Ok(value)
    }

    /// Read the complete live half-open interval, including an empty result.
    pub fn range(&mut self, store: &Store, start: &str, end: &str) -> Result<Vec<Version>> {
        self.reading(store)?;
        predicates::interval(start, end)?;
        let values = store.read_interval(self.base, start, end)?;
        self.require(Condition::Range {
            start: start.to_owned(),
            end: end.to_owned(),
        })?;
        Ok(values)
    }

    /// Protect the entire key predicate, even when this filtered page is empty.
    pub fn query_range(
        &mut self,
        store: &Store,
        query: &RangeQuery,
        cursor: Option<&str>,
        limits: PageLimits,
    ) -> Result<RangePage> {
        self.reading(store)?;
        let result = store.query_range(&self.base.into(), query, cursor, limits)?;
        self.require(guard(query))?;
        Ok(result)
    }

    /// A nonmatching write can affect ranking, so validate the entire cut.
    pub fn search(
        &mut self,
        store: &Store,
        text: &str,
        options: &SearchOptions,
    ) -> Result<SearchPage> {
        self.reading(store)?;
        let result = store.search(self.base, text, options)?;
        self.require(Condition::Head {})?;
        Ok(result)
    }

    pub fn write(&mut self, mutation: Mutation) -> Result<()> {
        self.request.mutations.push(mutation);
        if let Err(e) = super::super::validate_mutations(&self.request.mutations) {
            self.request.mutations.pop();
            return Err(e);
        }
        Ok(())
    }

    /// Keep the same base and request to resolve an uncertain acknowledgement.
    pub fn commit(&self, store: &mut Store) -> Result<TransactionOutcome> {
        store.transact(self.base, &self.request)
    }
}

fn guard(query: &RangeQuery) -> Condition {
    if let (Some(start), Some(end)) = (&query.start, &query.end) {
        return Condition::Range {
            start: start.clone(),
            end: end.clone(),
        };
    }
    if let Some(prefix) = &query.prefix {
        if prefix.len() == crate::MAX_ID_BYTES {
            return Condition::Unchanged {
                entity: prefix.clone(),
            };
        }
        for (i, c) in prefix.char_indices().rev() {
            if c == char::MAX {
                continue;
            }
            // Skip the surrogate gap when incrementing U+D7FF.
            let next = char::from_u32(c as u32 + 1).unwrap_or('\u{e000}');
            let end = format!("{}{next}", &prefix[..i]);
            return Condition::Range {
                start: prefix.clone(),
                end,
            };
        }
    }
    Condition::Head {}
}
