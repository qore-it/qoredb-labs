use super::super::super::archive::publish;
use super::basin::{Image, Publisher};
use super::{BAD, Overlay, Phases, Tip, ensure};
use crate::Result;
use crate::backup::{encode_hex, read_bounded, stream, sync_dir};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, mpsc},
    time::{Duration, Instant},
};

const MAX_LAYER: u64 = 256 << 20;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Seal {
    pub anchor: Tip,
    pub bytes: u64,
    hash: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    pub tip: Tip,
    pub seal: Option<Seal>,
}

impl Selection {
    fn publish(&self, dir: &Path, bill: &mut Phases) -> Result<usize> {
        let raw = serde_json::to_vec(self).map_err(|_| BAD)?;
        ensure(raw.len() <= 1024, BAD)?;
        publish(dir, "latest", &raw, bill)?;
        Ok(raw.len())
    }

    pub fn read(dir: &Path) -> Result<Self> {
        let bytes = read_bounded(&dir.join("selection/latest"), 1024)?;
        let selected: Self = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
        ensure(
            serde_json::to_vec(&selected).map_err(|_| BAD)? == bytes,
            BAD,
        )?;
        Ok(selected)
    }
}

#[derive(Default)]
pub(super) struct Ready {
    pub package: OnceLock<Instant>,
    pub layer: OnceLock<Seal>,
}

pub(in super::super) struct Rotation {
    pub(super) window: Option<Publisher>,
    path: PathBuf,
    ready: Arc<Ready>,
    anchor: Option<Tip>,
    at: u64,
    pub(super) selected: Selection,
    pub split: Option<(u64, mpsc::Sender<Tip>)>,
    pub blocked: u64,
    pub wait: Duration,
    pub switched: Option<(Instant, u64)>,
    pub selection: Duration,
    pub bytes: u64,
    pub initial_bytes: usize,
    pub extra: Option<(Duration, usize)>,
}

impl Rotation {
    pub(super) fn new(
        dir: &Path,
        tip: Tip,
        at: u64,
        closed: mpsc::Sender<Tip>,
        ready: Arc<Ready>,
    ) -> Result<Self> {
        Self::setup(dir, tip, at, closed, ready, None)
    }

    pub(super) fn setup(
        dir: &Path,
        tip: Tip,
        at: u64,
        closed: mpsc::Sender<Tip>,
        ready: Arc<Ready>,
        window: Option<Publisher>,
    ) -> Result<Self> {
        let path = dir.join("selection");
        if window.is_none() {
            fs::create_dir(&path)?;
        }
        fs::create_dir(dir.join("prefix"))?;
        sync_dir(dir)?;
        let selected = Selection { tip, seal: None };
        let initial_bytes = match &window {
            Some(writer) => writer.initial_bytes,
            None => selected.publish(&path, &mut Phases::default())?,
        };
        Ok(Self {
            window,
            path,
            ready,
            anchor: None,
            at,
            selected,
            split: Some((at, closed)),
            blocked: 0,
            wait: Duration::ZERO,
            switched: None,
            selection: Duration::ZERO,
            bytes: 0,
            initial_bytes,
            extra: None,
        })
    }

    pub fn retain(&mut self, tip: &Tip, bill: &mut Phases) -> Result<()> {
        ensure(self.window.is_none(), BAD)?;
        self.advance(tip, 0, &[], bill)
    }

    pub(super) fn advance(
        &mut self,
        tip: &Tip,
        folded: u64,
        images: &[Image],
        bill: &mut Phases,
    ) -> Result<()> {
        let start = Instant::now();
        ensure(
            self.selected.tip.n.checked_add(images.len().max(1) as u64) == Some(tip.n)
                && self.selected.tip.base == tip.base,
            BAD,
        )?;
        if tip.n == self.at {
            self.anchor = Some(tip.clone());
        }
        self.bytes += self.publish(tip, folded, images, bill)? as u64;
        bill.selection = start.elapsed();
        self.selection += bill.selection;
        Ok(())
    }

    fn publish(
        &mut self,
        tip: &Tip,
        folded: u64,
        images: &[Image],
        bill: &mut Phases,
    ) -> Result<usize> {
        // Neither a copied package nor a sealed prefix alone changes authority.
        let seal = self
            .ready
            .package
            .get()
            .and_then(|_| self.ready.layer.get())
            .cloned();
        if let Some(s) = &seal {
            ensure(
                Some(&s.anchor) == self.anchor.as_ref() && s.anchor.n < tip.n,
                BAD,
            )?;
        }
        let next = Selection {
            tip: tip.clone(),
            seal,
        };
        let bytes = if let Some(window) = &mut self.window {
            ensure(images.last().is_none_or(|img| img.tip == next.tip), BAD)?;
            window.publish(folded, images, next.seal.clone(), bill, |_| {})?
        } else {
            next.publish(&self.path, bill)?
        };
        if next.seal.is_some() && self.switched.is_none() {
            self.switched = Some((Instant::now(), tip.n));
        }
        self.selected = next;
        Ok(bytes)
    }

    pub(super) fn finish(&mut self, tip: &Tip) -> Result<()> {
        ensure(self.selected.tip == *tip, BAD)?;
        if self.switched.is_none() {
            let start = Instant::now();
            let bytes = self.publish(tip, 0, &[], &mut Phases::default())?;
            self.extra = Some((start.elapsed(), bytes));
        }
        ensure(self.switched.is_some() && self.selected.seal.is_some(), BAD)
    }
}

fn copy_layer(from: &Path, to: &Path, anchor: Tip) -> Result<Seal> {
    fs::create_dir(to)?;
    let mut out = File::create_new(to.join("overlay"))?;
    let (bytes, hash) = stream(File::open(from.join("overlay"))?, MAX_LAYER, Some(&mut out))?;
    out.sync_all()?;
    drop(out);
    sync_dir(to)?;
    sync_dir(to.parent().ok_or(BAD)?)?;
    ensure(
        bytes > 0 && stream(File::open(to.join("overlay"))?, MAX_LAYER, None)? == (bytes, hash),
        BAD,
    )?;
    Ok(Seal {
        anchor,
        bytes,
        hash: encode_hex(&hash),
    })
}

pub(super) fn seal(dir: &Path, anchor: Tip, ready: &Ready) -> Result<(Instant, Duration)> {
    let start = Instant::now();
    let layer = copy_layer(&dir.join("prefix"), &dir.join("sealed"), anchor)?;
    let done = Instant::now();
    ready.layer.set(layer).map_err(|_| BAD)?;
    Ok((done, done - start))
}

// A writable redb open must never modify the selected immutable bytes.
pub(super) fn reopen(dir: &Path, seal: &Seal) -> Result<Overlay> {
    let private = dir.join("working");
    let observed = copy_layer(&dir.join("sealed"), &private, seal.anchor.clone())?;
    ensure(observed == *seal, BAD)?;
    let index = Overlay::open(&private)?;
    ensure(index.cursor == seal.anchor, BAD)?;
    Ok(index)
}
