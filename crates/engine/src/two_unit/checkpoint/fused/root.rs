use std::path::Path;

use serde::{Deserialize, Serialize};

use super::super::{State, disk};
use super::lane::{DATA_START, MAX_LANE_BYTES};
use crate::{Error, Result, frame};

const MAGIC: &[u8] = b"QFC1";
const CAP: usize = 8192;
const NAME: &str = "fused.state";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Root {
    pub(super) state: State,
    pub(super) floor_end: u64,
    pub(super) newest_end: u64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) indexed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Root {
    pub(super) fn initial(state: State, indexed: bool) -> Self {
        Self {
            state,
            floor_end: DATA_START,
            newest_end: DATA_START,
            indexed,
        }
    }

    pub(super) fn read(root: &Path) -> Result<Self> {
        let bytes = disk::read_bounded(&root.join(NAME), CAP)?;
        let body = disk::checked(&bytes, MAGIC)?;
        let root: Self = serde_json::from_slice(body)
            .map_err(|_| Error::Corrupt("invalid fused checkpoint state"))?;
        root.validate()?;
        Ok(root)
    }

    pub(super) fn publish(self, root: &Path) -> Result<()> {
        self.validate()?;
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&frame::canonical(&self)?);
        disk::sign(&mut bytes, CAP)?;
        #[cfg(test)]
        let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::Root);
        disk::replace_root_state(root, NAME, "fused.pending", &bytes)
            .map_err(|error| Error::OutcomeUnknown(error.to_string()))
    }

    fn validate(self) -> Result<()> {
        self.state.validate()?;
        let oldest = self.state.floor();
        if self.state.tip != self.state.newest.through
            || self.state.info.head < self.state.tip
            || (self.state.tip != 0 && oldest.through == self.state.tip)
            || !(DATA_START..=self.newest_end).contains(&self.floor_end)
            || self.newest_end > MAX_LANE_BYTES
            || (oldest.through == 0 && self.floor_end != DATA_START)
            || (oldest.through == self.state.tip) != (self.floor_end == self.newest_end)
        {
            return Err(Error::Corrupt("invalid fused checkpoint positions"));
        }
        Ok(())
    }
}
