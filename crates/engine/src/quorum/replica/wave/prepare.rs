use super::*;

pub(super) struct Copy {
    file: catalog::Fork,
    time: (Instant, Instant),
}

pub(super) fn snapshot(source: &Catalog, root: &Path) -> Result<Copy> {
    let start = Instant::now();
    let file = source.fork(root)?;
    Ok(Copy {
        file,
        time: (start, Instant::now()),
    })
}

pub(in crate::quorum::replica) struct Ready {
    pub(super) parent: Head,
    pub(super) origin: (Pin, u64),
    pub(super) binding: Catalog,
    pub(super) view: BranchStore<Local>,
    pub(in crate::quorum::replica) path: WavePath,
    pub(in crate::quorum::replica) root: Root,
    pub(in crate::quorum::replica) plan: Batch,
    pub(in crate::quorum::replica) heads: Vec<Head>,
    pub(in crate::quorum::replica) entries: Vec<Mutation>,
}

impl Ready {
    pub(in crate::quorum::replica) fn check(&mut self) -> Result<()> {
        self.binding.check()?;
        let (pin, policy) = self.view.applied();
        if pin != self.root.pin
            || policy != self.root.tip.policy
            || pin.through != self.root.tip.slot
            || self.view.pending() != 0
            || self.view.catalog_info()?.head != pin.checkpoint
            || self.view.installed()?.as_ref() != Some(&self.root.tip.digest)
        {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }
}

pub(super) fn install(
    copy: Copy,
    local: Local,
    origin: (Pin, u64),
    parent: Head,
    inputs: Vec<tx::Input>,
    keys: Vec<String>,
) -> Result<Ready> {
    let start = Instant::now();
    let mut file = copy.file;
    file.binding.check()?;
    let mut view = BranchStore::open_replica(&file.dir, local)?;
    if view.applied() != origin
        || origin.0.through != parent.slot
        || origin.1 != parent.policy
        || view.installed()? != (parent.slot > 0).then(|| parent.digest.clone())
    {
        return Err(Failure::Corrupt);
    }
    view.buffer_publications()?;
    let (plan, permit, _) = view.recheck(Recheck::Full, inputs, None)?;
    if plan.outcomes.len() != keys.len() || keys.is_empty() || keys.len() as u64 > MAX_TAIL {
        return Err(Failure::Invalid);
    }
    let mut heads = vec![];
    let mut commands = vec![];
    let mut entries = vec![];
    let mut previous = parent.clone();
    for ((t, key), d) in permit.inputs().iter().zip(keys).zip(&plan.outcomes) {
        let command = Command {
            actor: t.actor,
            request: t.command_request(d.verdict, true),
        };
        let next = previous.advance_link(&key, d.verdict)?;
        if previous.advance(&command)? != next
            || d.receipt.sequence != next.slot
            || d.receipt.store_id != origin.0.domain
        {
            return Err(Failure::Corrupt);
        }
        entries.push(row(
            format!("vote/{}", next.digest),
            &Stored::Complete {
                prior: previous,
                command: command.clone(),
            },
        )?);
        commands.push(command);
        heads.push(next.clone());
        previous = next;
    }
    let items = commands
        .iter()
        .zip(&heads)
        .map(|(cmd, h)| (cmd.actor, &cmd.request, h.digest.as_str()))
        .collect::<Vec<_>>();
    let (draft, receipts) = view.draft_with(&items, Some(permit))?;
    if !receipts
        .iter()
        .copied()
        .eq(plan.outcomes.iter().map(|d| d.receipt))
    {
        return Err(Failure::Corrupt);
    }
    view.activate(draft)?;
    let built = Instant::now();
    let mut staged = PublicationWork::default();
    view.install(true, &mut staged, Local::stage_run, |_| Ok(()))?;
    file.binding.after_write()?;
    let installed = Instant::now();
    for (cmd, outcome) in commands.iter().zip(&plan.outcomes) {
        let branches::Action::Checked(record) = &cmd.request.action else {
            return Err(Failure::Corrupt);
        };
        if view.retry_decision(&record.input)? != Some(*outcome) {
            return Err(Failure::Corrupt);
        }
    }
    let pin = view.applied().0;
    let end = Instant::now();
    let path = WavePath {
        catalog: file.id.clone(),
        pin: pin.clone(),
        copy: copy.time,
        build: (start, built),
        install: (built, installed),
        verify: (installed, end),
        ready: end,
        copied_file_bytes: file.bytes,
        installed_file_bytes: file.binding.bytes(),
        reflink: file.cloned,
        staged,
        validated: commands.len() as u64,
    };
    let mut result = Ready {
        parent,
        origin,
        binding: file.binding,
        view,
        path,
        root: Root {
            id: file.id,
            tip: previous,
            pin,
        },
        plan,
        heads,
        entries,
    };
    result.check()?;
    result.path.verify.1 = Instant::now();
    Ok(result)
}
