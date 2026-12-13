use super::*;

impl<T: Transport> Publisher<T> {
    /// Resolve one retry without the caller supplying adjacent requests.
    pub fn receipt(&mut self, domain: StoreId, intent: &Intent) -> Result<Option<crate::Receipt>> {
        let pin = self.pin();
        if domain != pin.domain {
            return Err(Fault::Scope);
        }
        let Some(number) = self.at::<u64>(&pin, &format!("id/{}", intent.id), Selector::Latest)?
        else {
            return Ok(None);
        };
        let group = self.group(number)?;
        let slot = group
            .items
            .iter()
            .position(|item| item.id == intent.id)
            .ok_or(Fault::Corrupt)?;
        if group.items[slot] != *intent {
            return Err(Fault::Mismatch);
        }
        Ok(Some(crate::Receipt {
            store_id: domain,
            sequence: group.first + slot as u64,
            events: intent.changes.len() as u16,
        }))
    }

    pub fn read(&mut self, pin: &Pin, key: u8, as_of: Option<i64>) -> Result<Option<Row>> {
        if pin.domain != self.state.pin.domain || pin.checkpoint > self.state.pin.checkpoint {
            return Err(Fault::Scope);
        }
        let recorded: State = self
            .at(pin, ROOT, Selector::Latest)?
            .ok_or(Fault::Corrupt)?;
        if recorded.pin != *pin || recorded.arm != self.state.arm {
            return Err(Fault::Scope);
        }
        let selector = as_of.map_or(Selector::Latest, Selector::EventTime);
        let Some(number) = self.at::<u64>(pin, &format!("key/{key}"), selector)? else {
            return Ok(None);
        };
        if number > pin.group {
            return Err(Fault::Corrupt);
        }
        let group = self.group(number)?;
        for (i, item) in group.items.into_iter().enumerate() {
            for (ordinal, change) in item.changes.into_iter().enumerate() {
                if change.key == key {
                    return Ok(Some(Row {
                        position: group.first + i as u64,
                        ordinal,
                        change,
                    }));
                }
            }
        }
        Err(Fault::Corrupt)
    }

    pub fn group(&mut self, number: u64) -> Result<Group> {
        let seal = self.seal(number)?;
        let mut blocks = [None, None];
        for (route, link) in seal.objects.iter().enumerate() {
            if let Some(key) = link {
                let value = self.fetch(node(self.state.pin.epoch, route), key)?;
                let block: Fragment = serde_json::from_str(&value).map_err(|_| Fault::Corrupt)?;
                if block.commitment != seal.commitment || block.lane != route {
                    return Err(Fault::Corrupt);
                }
                blocks[route] = Some(block);
            }
        }
        let group = assemble(&seal, blocks)?;
        self.work.decoded += group.items.len() as u64;
        Ok(group)
    }

    pub(super) fn fetch(&mut self, owner: Node, key: &str) -> Result<String> {
        self.work.gets += 1;
        #[cfg(feature = "quorum")]
        if let Some(tail) = &mut self.tail {
            for object in tail.objects[usize::from(owner == Node::B)].iter().rev() {
                tail.examined += 1;
                if digest(object) == key {
                    tail.hits += 1;
                    self.work.fetched_bytes += object.len() as u64;
                    return Ok(object.clone());
                }
            }
        }
        let text = self
            .transport
            .exchange(owner, Call::Get { key: key.into() })?;
        self.work.fetched_bytes += text.len() as u64;
        if digest(&text) != key {
            return Err(Fault::Corrupt);
        }
        Ok(text)
    }

    pub(super) fn seal(&mut self, number: u64) -> Result<Seal> {
        let pin = self.pin();
        if number == 0 || number > pin.group {
            return Err(Fault::Invalid);
        }
        let seal: Seal = self
            .at(&pin, &format!("seal/{number}"), Selector::Latest)?
            .ok_or(Fault::Corrupt)?;
        let end = seal
            .count
            .checked_sub(1)
            .and_then(|offset| seal.first.checked_add(offset as u64))
            .ok_or(Fault::Corrupt)?;
        if seal.domain != pin.domain
            || seal.arm != self.state.arm
            || seal.group != number
            || seal.first == 0
            || !(1..=2).contains(&seal.count)
            || seal.epoch == 0
            || seal.epoch > pin.epoch
            || seal.previous_left >= number
            || end > pin.through
            || (number == pin.group && (end != pin.through || seal.commitment != pin.commitment))
        {
            return Err(Fault::Corrupt);
        }
        Ok(seal)
    }
}

pub(super) fn assemble(seal: &Seal, blocks: [Option<Fragment>; 2]) -> Result<Group> {
    let mut slots = vec![None; seal.count];
    match (&seal.ordered, seal.arm) {
        (Some(list), Design::Batch) if list.len() == slots.len() => {
            for (index, t) in list.iter().enumerate() {
                if t.slot != index {
                    return Err(Fault::Corrupt);
                }
                slots[index] = Some(t.clone());
            }
        }
        (None, Design::Frontier) => {}
        _ => return Err(Fault::Corrupt),
    }
    let mut values = [vec![], vec![]];
    let mut covered = [vec![false; seal.count], vec![false; seal.count]];
    for (route, block) in blocks.into_iter().enumerate() {
        let Some(block) = block else { continue };
        if block.values.is_empty() {
            return Err(Fault::Corrupt);
        }
        values[route] = block.values;
        match (block.tickets, seal.arm) {
            (None, Design::Batch) => {}
            (Some(list), Design::Frontier) => {
                for ticket in list {
                    let slot = ticket.slot;
                    let old = slots.get_mut(slot).ok_or(Fault::Corrupt)?;
                    if covered[route][slot]
                        || !ticket.keys.iter().any(|&k| lane(k) == route)
                        || old.as_ref().is_some_and(|t| *t != ticket)
                    {
                        return Err(Fault::Corrupt);
                    }
                    *old = Some(ticket);
                    covered[route][slot] = true;
                }
            }
            _ => return Err(Fault::Corrupt),
        }
    }
    let mut data = values.map(Vec::into_iter);
    let mut items = vec![];
    for slot in slots {
        let t = slot.ok_or(Fault::Corrupt)?;
        let mut changes = vec![];
        for key in t.keys {
            let route = lane(key);
            if seal.arm == Design::Frontier && !covered[route][t.slot] {
                return Err(Fault::Corrupt);
            }
            let change = data[route]
                .next()
                .filter(|v| v.key == key)
                .ok_or(Fault::Corrupt)?;
            changes.push(change);
        }
        items.push(Intent {
            id: t.id,
            guard: t.guard,
            changes,
        });
    }
    let group = Group {
        first: seal.first,
        number: seal.group,
        items,
    };
    if data.iter().any(|it| it.len() != 0) || seal.fingerprint(&group)? != seal.commitment {
        return Err(Fault::Corrupt);
    }
    Ok(group)
}
