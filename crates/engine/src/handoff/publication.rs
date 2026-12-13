use std::collections::BTreeSet;
use std::thread;

use super::*;

impl Seal {
    pub(super) fn fingerprint(&self, group: &Group) -> Result<String> {
        Ok(digest(&encode(&(
            self.domain,
            self.arm,
            self.epoch,
            &self.previous,
            self.previous_left,
            group,
        ))?))
    }
}

impl<T: Transport> Publisher<T> {
    /// One indivisible group. A retry must name the original complete group.
    pub fn publish(&mut self, domain: StoreId, epoch: u64, items: Vec<Intent>) -> Result<Group> {
        self.publish_indexed(domain, epoch, items, Vec::new())
    }

    pub(super) fn publish_indexed(
        &mut self,
        domain: StoreId,
        epoch: u64,
        items: Vec<Intent>,
        mut entries: Vec<Mutation>,
    ) -> Result<Group> {
        let pin = self.pin();
        if pin.domain != domain
            || pin.epoch != epoch
            || matches!(self.state.phase, Phase::Ready | Phase::Fenced)
        {
            return Err(Fault::Scope);
        }
        let custom_index = !entries.is_empty();
        if !(1..=2).contains(&items.len()) || self.state.profile.is_some() != custom_index {
            return Err(Fault::Invalid);
        }
        let mut keys = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut existing = None;
        for item in &items {
            if !seen.insert(item.id) || !(1..=8).contains(&item.changes.len()) {
                return Err(Fault::Invalid);
            }
            for c in &item.changes {
                if !keys.insert(c.key) || c.value.as_ref().is_some_and(|v| v.len() > 4096) {
                    return Err(Fault::Invalid);
                }
            }
            if let Some(number) =
                self.at::<u64>(&pin, &format!("id/{}", item.id), Selector::Latest)?
            {
                existing = Some(number);
            }
        }
        if let Some(number) = existing {
            let old = self.group(number)?;
            return if old.items == items {
                Ok(old)
            } else {
                Err(Fault::Mismatch)
            };
        }
        let mut changed = BTreeSet::new();
        for item in &items {
            if let Some(guard) = &item.guard {
                self.validate(guard, &changed)?;
            }
            for change in &item.changes {
                if change.value.is_none()
                    && self
                        .read(&pin, change.key, None)?
                        .is_none_or(|v| v.change.value.is_none())
                {
                    return Err(Fault::Conflict);
                }
                changed.insert(change.key);
            }
        }
        let group = Group {
            first: pin.through.checked_add(1).ok_or(Fault::Limit)?,
            number: pin.group.checked_add(1).ok_or(Fault::Limit)?,
            items,
        };
        let mut next = self.state.clone();
        next.pin.through = pin
            .through
            .checked_add(group.items.len() as u64)
            .ok_or(Fault::Limit)?;
        next.pin.group = group.number;
        let seal = self.prepare(&group)?;
        if seal.objects[0].is_some() {
            next.last_left = group.number;
        }
        next.pin.commitment = seal.commitment.clone();
        entries.push(put(format!("seal/{}", group.number), None, encode(&seal)?));
        for item in &group.items {
            entries.push(put(
                format!("id/{}", item.id),
                None,
                group.number.to_string(),
            ));
            if self.state.profile.is_none() {
                for c in &item.changes {
                    entries.push(put(
                        format!("key/{}", c.key),
                        Some(c.time),
                        group.number.to_string(),
                    ));
                }
            }
        }
        // Directory mutation order must not be a second outcome tape.
        entries.sort_unstable_by(|a, b| a.entity.cmp(&b.entity));
        self.transport.boundary(Boundary::Prepared, &self.work);
        self.persist(next, entries)?;
        self.transport.boundary(Boundary::Closed, &self.work);
        Ok(group)
    }

    // Validate the actual pointer and both positions, including tombstones.
    fn validate(&mut self, guard: &Guard, prior: &BTreeSet<u8>) -> Result<()> {
        let now = self.pin();
        if guard.pin.epoch != now.epoch || guard.start >= 127 || guard.pointer < 128 {
            return Err(Fault::Scope);
        }
        let range = [guard.start, guard.start + 1];
        if prior.contains(&guard.pointer) || range.iter().any(|k| prior.contains(k)) {
            return Err(Fault::Conflict);
        }
        let pointer = self
            .read(&guard.pin, guard.pointer, None)?
            .ok_or(Fault::Conflict)?;
        if pointer.change.value != Some(guard.start.to_string())
            || self.read(&now, guard.pointer, None)?.as_ref() != Some(&pointer)
        {
            return Err(Fault::Conflict);
        }
        for key in range {
            if let Some(row) = self.read(&now, key, None)?
                && (row.position > guard.pin.through || row.change.value.is_some())
            {
                return Err(Fault::Conflict);
            }
        }
        Ok(())
    }

    fn prepare(&mut self, group: &Group) -> Result<Seal> {
        let pin = &self.state.pin;
        let tickets: Vec<_> = group
            .items
            .iter()
            .enumerate()
            .map(|(slot, item)| Ticket {
                slot,
                id: item.id,
                guard: item.guard.clone(),
                keys: item.changes.iter().map(|v| v.key).collect(),
            })
            .collect();
        let mut seal = Seal {
            domain: pin.domain,
            arm: self.state.arm,
            epoch: pin.epoch,
            group: group.number,
            first: group.first,
            count: group.items.len(),
            previous: pin.commitment.clone(),
            previous_left: self.state.last_left,
            commitment: String::new(),
            objects: [None, None],
            ordered: None,
        };
        seal.commitment = seal.fingerprint(group)?;
        let mut a = vec![];
        let mut b = vec![];
        for route in 0..2 {
            let values: Vec<_> = group
                .items
                .iter()
                .flat_map(|item| &item.changes)
                .filter(|c| lane(c.key) == route)
                .cloned()
                .collect();
            if values.is_empty() {
                continue;
            }
            let local = (seal.arm == Design::Frontier).then(|| {
                tickets
                    .iter()
                    .filter(|t| t.keys.iter().any(|&k| lane(k) == route))
                    .cloned()
                    .collect()
            });
            let text = encode(&Fragment {
                commitment: seal.commitment.clone(),
                lane: route,
                values,
                tickets: local,
            })?;
            seal.objects[route] = Some(digest(&text));
            self.work.object_bytes += text.len() as u64;
            match node(pin.epoch, route) {
                Node::A => a.push(text),
                Node::B => b.push(text),
            }
        }
        if seal.arm == Design::Batch {
            seal.ordered = Some(tickets);
        }
        self.work.puts += u64::from(!a.is_empty()) + u64::from(!b.is_empty());
        #[cfg(feature = "quorum")]
        if let Some(tail) = &mut self.tail {
            if pin.epoch != 1 || seal.arm != Design::Batch || tail.rows.len() >= 8 {
                return Err(Fault::Scope);
            }
            tail.objects[0].extend(a);
            tail.objects[1].extend(b);
            return Ok(seal);
        }
        let transport = &self.transport;
        let send = |node, objects: Vec<String>| -> Result<()> {
            if !objects.is_empty() {
                transport.exchange(
                    node,
                    Call::Put {
                        epoch: pin.epoch,
                        objects,
                    },
                )?;
            }
            Ok(())
        };
        if !a.is_empty() && !b.is_empty() {
            thread::scope(|scope| {
                let other = scope.spawn(|| send(Node::B, b));
                let here = send(Node::A, a);
                other.join().map_err(|_| Fault::Unavailable)??;
                here
            })?;
        } else {
            send(Node::A, a)?;
            send(Node::B, b)?;
        }
        Ok(seal)
    }
}
