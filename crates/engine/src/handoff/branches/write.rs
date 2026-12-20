use super::*;

impl<T: Transport> BranchStore<T> {
    pub fn commit(&mut self, actor: u32, request: &Request) -> Result<Receipt> {
        // A certified decision is only trusted through the replicated path.
        #[cfg(feature = "quorum")]
        if matches!(&request.action, Action::Checked(_)) {
            return Err(Error::Forbidden);
        }
        self.process(actor, request, false, None)
            .map(|(receipt, _)| receipt)
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn validate_command(
        &mut self,
        actor: u32,
        request: &Request,
    ) -> Result<Option<Receipt>> {
        if matches!(&request.action, Action::Checked(_)) {
            return self.check_command(actor, request);
        }
        let (receipt, repeated) = self.process(actor, request, true, None)?;
        Ok(repeated.then_some(receipt))
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn apply_replicated(
        &mut self,
        actor: u32,
        request: &Request,
        tag: &str,
    ) -> Result<Receipt> {
        if matches!(&request.action, Action::Checked(_)) {
            return self.decide_command(actor, request, tag);
        }
        self.process(actor, request, false, Some(tag))
            .map(|(receipt, _)| receipt)
    }

    fn process(
        &mut self,
        actor: u32,
        request: &Request,
        validate_only: bool,
        tag: Option<&str>,
    ) -> Result<(Receipt, bool)> {
        let view = &request.base;
        let branch = view.branch;
        let now = self.publisher.pin();
        if matches!(self.publisher.state.phase, Phase::Ready | Phase::Fenced) {
            return Err(Error::Stale);
        }
        let mut access = view.clone();
        access.policy = self.policy.revision;
        let mut anchor = self.authorize(actor, &access)?;
        if let Action::Update(writes) = &request.action {
            self.permit_writes(writes)?;
        }
        let request_hash = digest(&encode(&(actor, request))?);
        if let Some(seq) =
            self.publisher
                .at::<u64>(&now, &format!("id/{}", request.id), Selector::Latest)?
        {
            let old = self.event(seq)?;
            if old.request != request.id || old.marker.request_hash != request_hash {
                return Err(Error::Mismatch);
            }
            return Ok((
                Receipt {
                    store_id: now.domain,
                    sequence: seq,
                    events: old.documents.len() as u16,
                },
                true,
            ));
        }
        if view.policy != self.policy.revision {
            return Err(Error::Stale);
        }
        let seq = now.through.checked_add(1).ok_or(Error::Limit)?;
        let mut entries = vec![];
        let mut changes = vec![];
        let mut next_policy = None;
        let mut touched = BTreeSet::new();
        let (kind, prior, origin) = match &request.action {
            Action::Fork { child, owner } => {
                if self.anchor(*child, &now)?.is_some() {
                    return Err(Error::Conflict);
                }
                if anchor.ancestors.len() >= 32 {
                    return Err(Error::Limit);
                }
                let dir = self.directory(view, &anchor)?;
                anchor.ancestors.insert(
                    branch,
                    Upper {
                        through: view.cut.through,
                        checkpoint: view.cut.checkpoint,
                    },
                );
                anchor.parent = Some(view.clone());
                anchor.private_keys.clear();
                anchor.owner = *owner;
                anchor.head = seq;
                entries.extend(root_changes(*child, anchor, &dir)?);
                (Kind::Fork, 0, *child)
            }
            Action::Policy(rule) => {
                if actor != 0 || branch != 0 {
                    return Err(Error::Forbidden);
                }
                let policy = self.changed_policy(rule, seq)?;
                entries.push(put(ACCESS.into(), None, encode(&policy)?));
                next_policy = Some(policy);
                (Kind::Policy(rule.clone()), 0, branch)
            }
            Action::Update(writes) => {
                if view.cut.epoch != now.epoch {
                    return Err(Error::Stale);
                }
                let current = self.anchor(branch, &now)?.ok_or(Error::Gap)?;
                if current.head != anchor.head {
                    return Err(Error::Conflict);
                }
                let latest = View {
                    branch,
                    cut: now.clone(),
                    policy: self.policy.revision,
                };
                let mut dir = self.directory(&latest, &current)?;
                let prior = current.head;
                let mut anchor = current;
                let (indexed, written, tiles) =
                    self.index_writes(branch, &mut anchor, &mut dir, writes, seq)?;
                entries.extend(indexed);
                changes = written;
                touched = tiles;
                anchor.head = seq;
                entries.extend(root_changes(branch, anchor, &dir)?);
                (Kind::Update, prior, branch)
            }
            #[cfg(feature = "quorum")]
            Action::Checked(_) => return Err(Error::Forbidden),
        };
        let events = changes.len() as u16;
        let marker = Marker {
            branch: origin,
            prior,
            kind,
            request_hash,
        };
        changes.push(Change {
            key: MARKER,
            time: 0,
            value: Some(encode(&marker)?),
        });
        let item = Intent {
            id: request.id,
            guard: None,
            changes,
        };
        let receipt = Receipt {
            store_id: now.domain,
            sequence: seq,
            events,
        };
        if validate_only {
            return Ok((receipt, false));
        }
        if let Some(bound) = tag {
            entries.push(put(APPLIED.into(), None, encode(&bound)?));
        }
        let published =
            self.publisher
                .publish_indexed(now.domain, now.epoch, vec![item], entries)?;
        if published.first != seq || published.number != seq {
            return Err(Error::Gap);
        }
        for tile in touched {
            self.heat.remove(&(branch, tile));
        }
        if let Some(policy) = next_policy {
            self.policy = policy;
            self.heat.clear();
        }
        Ok((receipt, false))
    }

    /// Index one ordered write set at `seq` on top of `anchor`. The ordinary
    /// and certified paths share this so they cannot diverge.
    pub(super) fn index_writes(
        &mut self,
        branch: u32,
        anchor: &mut Anchor,
        dir: &mut Directory,
        writes: &[Write],
        seq: u64,
    ) -> Result<(Vec<Mutation>, Vec<Change>, BTreeSet<u8>)> {
        let mut patches = BTreeMap::<u8, Vec<Document>>::new();
        for (i, w) in writes.iter().enumerate() {
            patches.entry(w.key / 8).or_default().push(Document {
                key: w.key,
                id: VersionId {
                    transaction: seq,
                    ordinal: i as u16,
                },
                previous: None,
                time: w.time,
                edit: w.edit.clone(),
            });
        }
        let mut entries = vec![];
        let mut touched = BTreeSet::new();
        let mut ordered = vec![];
        for (tile, mut patch) in patches {
            touched.insert(tile);
            let layers = self.layers(dir.get(&tile))?;
            for doc in &mut patch {
                let head = layers.get(doc.key);
                match doc.edit {
                    Edit::Delete(_) if head.is_none_or(|m| m.length.is_none()) => {
                        return Err(Error::Conflict);
                    }
                    Edit::Restore(_) if head.is_none_or(|m| m.length.is_some()) => {
                        return Err(Error::Conflict);
                    }
                    _ => {}
                }
                doc.previous = head.map(|m| m.id);
            }
            entries.push(self.index(branch, tile, dir, layers, &patch)?);
            ordered.extend(patch);
        }
        ordered.sort_by_key(|d| d.id.ordinal);
        let mut changes = vec![];
        for doc in ordered {
            anchor.private_keys.insert(doc.key);
            entries.push(put(
                version_key(branch, doc.key),
                Some(doc.time),
                encode(&doc.id)?,
            ));
            let data = encode(&(doc.previous, doc.edit))?;
            if data.len() > 4096 {
                return Err(Error::Limit);
            }
            changes.push(Change {
                key: doc.key,
                time: doc.time,
                value: Some(data),
            });
        }
        Ok((entries, changes, touched))
    }

    pub(super) fn permit_writes(&self, writes: &[Write]) -> Result<()> {
        if !(1..=7).contains(&writes.len()) {
            return Err(Error::Limit);
        }
        let mut seen = BTreeSet::new();
        for w in writes {
            if !seen.insert(w.key)
                || w.key == MARKER
                || matches!(w.edit, Edit::Denied | Edit::Erased)
            {
                return Err(Error::Invalid);
            }
            if let Edit::Put(value) | Edit::Restore(value) | Edit::Delete(value) = &w.edit
                && value.len() > 4096
            {
                return Err(Error::Limit);
            }
            if self.policy.erased.contains(&w.key) {
                return Err(Error::Erased);
            }
            if self.policy.denied.contains(&w.key) {
                return Err(Error::Forbidden);
            }
        }
        Ok(())
    }

    pub(super) fn changed_policy(&mut self, rule: &Rule, revision: u64) -> Result<Policy> {
        let mut policy = self.policy.clone();
        policy.revision = revision;
        match *rule {
            Rule::Block(b, blocked) => {
                if b == 0 || self.anchor(b, &self.publisher.pin())?.is_none() {
                    return Err(Error::Invalid);
                }
                if blocked {
                    policy.blocked.insert(b);
                } else {
                    policy.blocked.remove(&b);
                }
            }
            Rule::Deny(k, denied) if k != MARKER => {
                if denied {
                    policy.denied.insert(k);
                } else {
                    policy.denied.remove(&k);
                }
            }
            Rule::Erase(k) if k != MARKER => {
                policy.erased.insert(k);
            }
            _ => return Err(Error::Invalid),
        }
        Ok(policy)
    }

    fn index(
        &mut self,
        branch: u32,
        tile: u8,
        dir: &mut Directory,
        mut layers: Layers,
        docs: &[Document],
    ) -> Result<Mutation> {
        let heat = self.heat.get(&(branch, tile)).copied().unwrap_or_default();
        if self.frontier {
            layers.omit_postings();
        }
        let (base, mut block) = layers.update(self.plan, docs, heat)?;
        block.redact(&self.policy.erased);
        let checkpoint = self
            .publisher
            .pin()
            .checkpoint
            .checked_add(1)
            .ok_or(Error::Limit)?;
        let path = format!(
            "block/{branch}/{tile}/{}",
            if base { "base" } else { "delta" }
        );
        let data = encode(&block)?;
        let link = Link {
            path: path.clone(),
            checkpoint,
            checksum: digest(&data),
        };
        if base {
            dir.insert(
                tile,
                Tile {
                    base: link,
                    delta: None,
                },
            );
            self.work.base_writes += 1;
        } else {
            dir.get_mut(&tile).ok_or(Error::Gap)?.delta = Some(link);
            self.work.delta_writes += 1;
        }
        self.work.blocks += 1;
        self.work.rows += block.rows() as u64;
        self.work.postings += block.posting_count() as u64;
        self.work.block_bytes += data.len() as u64;
        Ok(put(path, None, data))
    }

    /// Explicitly withdraw the current projection, never a logical delete.
    pub fn invalidate(&mut self, actor: u32, branch: u32) -> Result<()> {
        self.maintenance(actor)?;
        self.anchor(branch, &self.publisher.pin())?
            .ok_or(Error::Invalid)?;
        let entry = put(directory_key(branch), None, "null".into());
        self.publisher
            .persist(self.publisher.state.clone(), vec![entry])?;
        Ok(())
    }

    fn maintenance(&self, actor: u32) -> Result<()> {
        if actor != 0 {
            return Err(Error::Forbidden);
        }
        if !matches!(self.publisher.state.phase, Phase::Active) {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// The independent version directory needs one seek per divergent key.
    pub fn rebuild(&mut self, actor: u32, branch: u32) -> Result<()> {
        self.maintenance(actor)?;
        let anchor = self
            .anchor(branch, &self.publisher.pin())?
            .ok_or(Error::Invalid)?;
        let mut dir = match &anchor.parent {
            Some(base) => {
                let parent = self.anchor(base.branch, &base.cut)?.ok_or(Error::Gap)?;
                self.directory(base, &parent)?
            }
            None => Directory::new(),
        };
        let mut patches = BTreeMap::<u8, Vec<Document>>::new();
        let mut by_position = BTreeMap::<u64, Vec<(u8, VersionId)>>::new();
        for &key in &anchor.private_keys {
            let id: VersionId = self
                .publisher
                .at(
                    &self.publisher.pin(),
                    &version_key(branch, key),
                    Selector::Latest,
                )?
                .ok_or(Error::Gap)?;
            if id.transaction > anchor.head {
                return Err(Error::Gap);
            }
            by_position
                .entry(id.transaction)
                .or_default()
                .push((key, id));
        }
        for (position, keys) in by_position {
            let event = self.event(position)?;
            self.work.rebuild_groups += 1;
            if event.marker.branch != branch {
                return Err(Error::Gap);
            }
            for (key, id) in keys {
                let mut doc = event
                    .documents
                    .get(usize::from(id.ordinal))
                    .filter(|d| d.id == id && d.key == key)
                    .ok_or(Error::Gap)?
                    .clone();
                if self.policy.erased.contains(&key) {
                    doc.edit = Edit::Erased;
                }
                patches.entry(key / 8).or_default().push(doc);
            }
        }
        let mut entries = vec![];
        for (tile, patch) in patches {
            let layers = self.layers(dir.get(&tile))?;
            entries.push(self.index(branch, tile, &mut dir, layers, &patch)?);
        }
        entries.extend(root_changes(branch, anchor, &dir)?);
        self.publisher
            .persist(self.publisher.state.clone(), entries)?;
        self.heat.retain(|(b, _), _| *b != branch);
        Ok(())
    }
}
