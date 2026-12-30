//! Reopenable event source store using selected metadata and addressed units.

use super::codec::Ordinal;
use super::files::{
    read_pointer, read_selector, read_unit, write_pointer, write_selector_file, write_unit_file,
};
use super::format::{Format, Record};
use super::schema::{
    Pin, Refusal, Selector, Token, UnitDesc, Work, first_seq, locate, safe_relative,
};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub struct Store {
    pub root: PathBuf,
    pub domain: String,
    pub selector: Selector,
    pub revision: u64,
    cache: BTreeMap<u128, Vec<Record>>,
}

impl Store {
    pub fn create(
        root: &Path,
        domain: &str,
        format: Format,
        path: &str,
        records: &[Record],
        work: &mut Work,
    ) -> Result<Self, Refusal> {
        fs::create_dir_all(root.join("meta"))?;
        let desc = write_unit_file(root, domain, Ordinal::ZERO, format, path, records, work)?;
        let selector = Selector {
            revision: 1,
            domain: domain.to_owned(),
            units: vec![desc],
        };
        selector.validate(domain, None)?;
        write_selector_file(root, &selector, work)?;
        write_pointer(root, 1, work)?;
        Ok(Self {
            root: root.to_path_buf(),
            domain: domain.to_owned(),
            selector,
            revision: 1,
            cache: BTreeMap::new(),
        })
    }

    pub fn open(root: &Path, domain: &str, work: &mut Work) -> Result<Self, Refusal> {
        let revision = read_pointer(root, work)?;
        let selector = read_selector(root, revision, domain, None, work)?;
        Ok(Self {
            root: root.to_path_buf(),
            domain: domain.to_owned(),
            selector,
            revision,
            cache: BTreeMap::new(),
        })
    }

    pub fn open_at_revision(
        root: &Path,
        domain: &str,
        revision: u64,
        work: &mut Work,
    ) -> Result<Self, Refusal> {
        let current = read_pointer(root, work)?;
        if current != revision {
            return Err(Refusal::StaleSelection);
        }
        let selector = read_selector(root, revision, domain, None, work)?;
        Ok(Self {
            root: root.to_path_buf(),
            domain: domain.to_owned(),
            selector,
            revision,
            cache: BTreeMap::new(),
        })
    }

    pub fn head(&self) -> Ordinal {
        self.selector.head()
    }

    fn load_segment(&mut self, segment: Ordinal, work: &mut Work) -> Result<Vec<Record>, Refusal> {
        if let Some(records) = self.cache.get(&segment.0) {
            return Ok(records.clone());
        }
        if segment.0 >= self.selector.units.len() as u128 {
            return Err(Refusal::BeyondHead);
        }
        let desc = self
            .selector
            .units
            .iter()
            .find(|desc| desc.segment == segment)
            .ok_or(Refusal::Gap)?;
        let records = read_unit(&self.root, &self.domain, desc, work)?;
        self.cache.insert(segment.0, records.clone());
        Ok(records)
    }

    pub fn read_record(
        &mut self,
        seq: Ordinal,
        work: &mut Work,
    ) -> Result<Option<Record>, Refusal> {
        if seq >= self.head() {
            return Ok(None);
        }
        let (segment, slot) = locate(seq);
        let slot = usize::try_from(slot).map_err(|_| Refusal::Overflow)?;
        let records = self.load_segment(segment, work)?;
        let record = records.get(slot).ok_or(Refusal::Gap)?.clone();
        if record.seq != seq {
            return Err(Refusal::BadOrder);
        }
        Ok(Some(record))
    }

    pub fn resume(
        &mut self,
        token: &Token,
        work: &mut Work,
    ) -> Result<(Vec<Record>, Token), Refusal> {
        if token.domain != self.domain {
            return Err(Refusal::ForeignToken);
        }
        let head = self.head();
        if token.next_seq > head {
            return Err(Refusal::StaleToken);
        }
        let mut records = Vec::new();
        let mut at = token.next_seq;
        while at < head {
            let record = self.read_record(at, work)?.ok_or(Refusal::Gap)?;
            records.push(record);
            at = at.checked_add(1).ok_or(Refusal::Overflow)?;
        }
        Ok((
            records,
            Token {
                domain: self.domain.clone(),
                next_seq: at,
            },
        ))
    }

    pub fn view_through(
        &mut self,
        pin: &Pin,
        work: &mut Work,
    ) -> Result<BTreeMap<String, String>, Refusal> {
        if pin.domain != self.domain {
            return Err(Refusal::ForeignToken);
        }
        if pin.through > self.head() {
            return Err(Refusal::StaleToken);
        }
        let mut state = BTreeMap::new();
        let mut at = Ordinal::ZERO;
        while at < pin.through {
            let record = self.read_record(at, work)?.ok_or(Refusal::Gap)?;
            for member in &record.members {
                state.insert(member.key.clone(), member.value.clone());
            }
            at = at.checked_add(1).ok_or(Refusal::Overflow)?;
        }
        Ok(state)
    }

    pub fn lookup_request(
        &mut self,
        request: &str,
        intent: &str,
        work: &mut Work,
    ) -> Result<Record, Refusal> {
        work.request_lookups += 1;
        let head = self.head();
        let mut at = Ordinal::ZERO;
        while at < head {
            let record = self.read_record(at, work)?.ok_or(Refusal::Gap)?;
            if record.request == request {
                if record.intent != intent {
                    return Err(Refusal::ChangedIntent(request.to_owned()));
                }
                return Ok(record);
            }
            at = at.checked_add(1).ok_or(Refusal::Overflow)?;
        }
        Err(Refusal::RequestNotFound)
    }

    pub fn stage_unit(
        &self,
        segment: Ordinal,
        format: Format,
        path: &str,
        records: &[Record],
        work: &mut Work,
    ) -> Result<UnitDesc, Refusal> {
        write_unit_file(
            &self.root,
            &self.domain,
            segment,
            format,
            path,
            records,
            work,
        )
    }

    pub fn write_selector_revision(
        &mut self,
        revision: u64,
        units: Vec<UnitDesc>,
        work: &mut Work,
    ) -> Result<Selector, Refusal> {
        let selector = Selector {
            revision,
            domain: self.domain.clone(),
            units,
        };
        write_selector_file(&self.root, &selector, work)?;
        Ok(selector)
    }

    pub fn try_select(
        &mut self,
        revision: u64,
        expected: &[Record],
        work: &mut Work,
    ) -> Result<(), Refusal> {
        let candidate = match read_selector(
            &self.root,
            revision,
            &self.domain,
            Some(expected.len()),
            work,
        ) {
            Ok(selector) => selector,
            Err(error) => {
                work.failed_selections += 1;
                return Err(error);
            }
        };
        let mut checked = Vec::new();
        for desc in &candidate.units {
            let records = match read_unit(&self.root, &self.domain, desc, work) {
                Ok(records) => records,
                Err(error) => {
                    work.failed_selections += 1;
                    return Err(error);
                }
            };
            let start = match first_seq(desc.segment) {
                Ok(value) => value,
                Err(error) => {
                    work.failed_selections += 1;
                    return Err(error);
                }
            };
            let end = match start.checked_add(records.len() as u128) {
                Some(value) => value,
                None => {
                    work.failed_selections += 1;
                    return Err(Refusal::Overflow);
                }
            };
            let slice = match (usize::try_from(start.0), usize::try_from(end.0)) {
                (Ok(low), Ok(high)) => match expected.get(low..high) {
                    Some(slice) => slice,
                    None => {
                        work.failed_selections += 1;
                        return Err(Refusal::Gap);
                    }
                },
                _ => {
                    work.failed_selections += 1;
                    return Err(Refusal::Overflow);
                }
            };
            if records != slice {
                work.failed_selections += 1;
                return Err(Refusal::ContentMismatch);
            }
            checked.extend(records);
        }
        if checked != expected {
            work.failed_selections += 1;
            return Err(Refusal::ContentMismatch);
        }
        if let Err(error) = write_pointer(&self.root, revision, work) {
            work.failed_selections += 1;
            return Err(error);
        }
        self.selector = candidate;
        self.revision = revision;
        self.cache.clear();
        work.selections += 1;
        Ok(())
    }

    pub fn retire(&self, path: &str, work: &mut Work) -> Result<(), Refusal> {
        let relative = safe_relative(path).ok_or(Refusal::InvalidPath)?;
        fs::remove_file(self.root.join(relative)).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                Refusal::MissingSelectedFile(path.to_owned())
            } else {
                Refusal::from(error)
            }
        })?;
        work.retirements += 1;
        Ok(())
    }
}
