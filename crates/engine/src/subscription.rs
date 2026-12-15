//! One durable outstanding delivery per named consumer on the main feed.

#[cfg(test)]
mod crash;
mod live;
mod registry;

pub(crate) use live::Live;
pub(crate) use registry::check_registry;

use crate::error::StorageResult;
use crate::read::feed_snapshot;
use crate::types::{MAX_EXAMINED, MAX_RETURN_BYTES, validate_id};
use crate::{
    Cut, Error, MAX_MUTATIONS, PageLimits, RecoveryMode, Result, Store, StoreId, Transaction,
    frame, observe_health, require_health, schema,
};
use redb::{Database, ReadTransaction, ReadableDatabase};
use registry::{Offer, State};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::fs::File;
use std::io::Read;
use std::sync::{Arc, Weak, atomic::AtomicBool};

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubscriptionStatus {
    pub name: String,
    pub store_id: StoreId,
    pub started_after: u64,
    pub acknowledged: u64,
    pub pending_through: Option<u64>,
    pub head: u64,
    pub lag: u64,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    pub name: String,
    /// Head at first delivery. The batch covers `(after, through]`.
    pub cut: Cut,
    pub after: u64,
    pub through: u64,
    pub items: Vec<Transaction>,
    pub decoded_bytes: usize,
    /// None only when caught up. Acknowledge after durable application.
    pub token: Option<String>,
}

/// A worker may own this handle while the store continues to serve writes.
/// Clones share one checkpoint, not a work queue with exclusive leases.
#[derive(Clone)]
pub struct Subscriber {
    db: Weak<Database>,
    tier: Option<crate::tier::Tier>,
    poisoned: Arc<AtomicBool>,
    signal: Arc<live::Signal>,
    mode: RecoveryMode,
    id: StoreId,
    name: String,
}

impl Store {
    /// Start after an existing feed position. Repeating creation never rewinds.
    pub fn subscribe(&mut self, name: &str, after: u64) -> Result<SubscriptionStatus> {
        self.require_main_feed()?;
        validate_id(name)?;
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            if after > info.head {
                return Err(Error::Invalid("subscription starts beyond the feed"));
            }
            if let Some(state) = registry::find(&read, &info, name)? {
                if state.started_after != after {
                    return Err(Error::Invalid(
                        "subscription already has another starting position",
                    ));
                }
                return Ok(state.status(info.head));
            }
            drop(read);
            let state = State::new(info.store_id, name, after);
            registry::persist(&self.db, self.mode, &self.poisoned, None, &state)?;
            Ok(state.status(info.head))
        })
    }

    /// Reattach by name. A missing subscription must be explicitly created.
    pub fn subscriber(&self, name: &str) -> Result<Subscriber> {
        self.require_main_feed()?;
        validate_id(name)?;
        let worker = Subscriber {
            db: Arc::downgrade(&self.db),
            tier: self.tier.clone(),
            poisoned: Arc::clone(&self.poisoned),
            signal: self.live.get_or_init(Live::new).signal(),
            mode: self.mode,
            id: self.info()?.store_id,
            name: name.into(),
        };
        worker.status()?;
        Ok(worker)
    }

    fn require_main_feed(&self) -> Result<()> {
        if self.extents.is_some() {
            return Err(Error::Unsupported("subscriptions require a one-file store"));
        }
        Ok(())
    }
}

impl Subscriber {
    fn access<T>(
        &self,
        work: impl FnOnce(&Database, ReadTransaction, State, u64) -> Result<T>,
    ) -> Result<T> {
        let value = observe_health(&self.poisoned, || {
            let db = self
                .db
                .upgrade()
                .filter(|_| self.signal.open())
                .ok_or(Error::Invalid("subscription source closed"))?;
            let read = db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            if info.store_id != self.id {
                return Err(Error::Corrupt("subscription source identity changed"));
            }
            let state = registry::find(&read, &info, &self.name)?
                .ok_or(Error::Invalid("unknown subscription"))?;
            work(&db, read, state, info.head)
        })?;
        require_health(&self.poisoned)?;
        Ok(value)
    }

    pub fn status(&self) -> Result<SubscriptionStatus> {
        self.access(|_, _, state, head| Ok(state.status(head)))
    }

    /// Return one complete page. The original page is durable before exposure.
    /// Insufficient redelivery budgets are errors; they never shorten the page.
    pub fn poll(&self, limits: PageLimits) -> Result<Delivery> {
        limits.validate()?;
        self.access(|db, read, state, head| {
            if let Some(offer) = &state.pending {
                return state.replay(&read, offer, limits, self.tier.as_ref());
            }
            let cut = Cut {
                store_id: self.id,
                sequence: head,
            };
            if state.acknowledged == head {
                return Ok(state.delivery(cut, Vec::new(), 0, None));
            }
            let page = feed_snapshot(
                &read,
                None,
                self.tier.as_ref(),
                cut,
                state.acknowledged,
                limits,
            )?;
            drop(read);
            let through = page
                .items
                .last()
                .ok_or(Error::Corrupt("empty delivery behind head"))?
                .sequence;
            let mut nonce = [0; 16];
            File::open("/dev/urandom")?.read_exact(&mut nonce)?;
            let token = state.token(cut, through, nonce, &page.items)?;
            let mut updated = state.clone();
            updated.pending = Some(Offer {
                head,
                through,
                nonce,
                token: token.clone(),
            });
            registry::persist(db, self.mode, &self.poisoned, Some(&state), &updated)?;
            Ok(state.delivery(cut, page.items, page.decoded_bytes, Some(token)))
        })
    }

    /// Confirm precisely the offered batch. The most recent ACK is idempotent,
    /// even if the next page has already been offered.
    pub fn ack(&self, token: &str) -> Result<SubscriptionStatus> {
        if !registry::valid_token(token) {
            return Err(Error::Invalid("invalid subscription token"));
        }
        self.access(|db, read, state, head| {
            if state.last_ack.as_deref() == Some(token) {
                return Ok(state.status(head));
            }
            let offer = state
                .pending
                .as_ref()
                .filter(|o| o.token == token)
                .ok_or(Error::Invalid("token does not match outstanding delivery"))?;
            let limits = PageLimits {
                rows: MAX_MUTATIONS,
                examined: MAX_EXAMINED,
                bytes: MAX_RETURN_BYTES,
            };
            state.replay(&read, offer, limits, self.tier.as_ref())?;
            drop(read);
            let mut updated = state.clone();
            updated.acknowledged = offer.through;
            updated.last_ack = Some(token.into());
            updated.pending = None;
            registry::persist(db, self.mode, &self.poisoned, Some(&state), &updated)?;
            Ok(updated.status(head))
        })
    }
}

impl State {
    fn token(
        &self,
        cut: Cut,
        through: u64,
        nonce: [u8; 16],
        items: &[Transaction],
    ) -> Result<String> {
        let mut hash = Sha256::new();
        hash.update(b"qoredb/subscription/v1\0");
        hash.update(frame::canonical(&(
            cut,
            &self.name,
            self.acknowledged,
            through,
            nonce,
        ))?);
        for item in items {
            hash.update(Sha256::digest(frame::canonical(item)?));
        }
        let mut token = String::with_capacity(64);
        for b in hash.finalize() {
            write!(token, "{b:02x}").expect("writing to String");
        }
        Ok(token)
    }

    fn delivery(
        &self,
        cut: Cut,
        items: Vec<Transaction>,
        decoded_bytes: usize,
        token: Option<String>,
    ) -> Delivery {
        Delivery {
            name: self.name.clone(),
            cut,
            after: self.acknowledged,
            through: items.last().map_or(self.acknowledged, |t| t.sequence),
            items,
            decoded_bytes,
            token,
        }
    }

    fn replay(
        &self,
        read: &ReadTransaction,
        offer: &Offer,
        limits: PageLimits,
        tier: Option<&crate::tier::Tier>,
    ) -> Result<Delivery> {
        let end = Cut {
            store_id: self.store_id,
            sequence: offer.through,
        };
        let page = feed_snapshot(read, None, tier, end, self.acknowledged, limits)?;
        if page.next.is_some() {
            return Err(Error::Limit("outstanding delivery exceeds page budget"));
        }
        let cut = Cut {
            sequence: offer.head,
            ..end
        };
        if page.items.last().map(|t| t.sequence) != Some(offer.through)
            || self.token(cut, offer.through, offer.nonce, &page.items)? != offer.token
        {
            return Err(Error::Corrupt(
                "delivery no longer matches committed history",
            ));
        }
        Ok(self.delivery(
            cut,
            page.items,
            page.decoded_bytes,
            Some(offer.token.clone()),
        ))
    }
}
