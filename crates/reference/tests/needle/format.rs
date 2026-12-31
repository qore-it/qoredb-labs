//! Fixed Needle geometry: scoped high24 arena, 13 B suffix, 21 B slots, 512 B pages.
use super::codec::Capsule;
pub use super::tenon_format::{ANSWER, Answer, Name, Result, need, sha256};
use std::collections::BTreeSet;

pub type High = [u8; 4];
pub type Suffix = [u8; 13];

pub const HIGH_BYTES: usize = 3;
pub const SUFFIX_BYTES: usize = 13;
pub const POSITION_BYTES: usize = 8;
pub const SLOT_BYTES: usize = 21;
pub const HEADER: usize = 8;
pub const SLOTS: usize = 24;
pub const PAGE_BYTES: usize = 512;
pub const SEAL: usize = 32;
pub const RULE_HEADER: usize = 16;
pub const RULE_BYTES: usize = 12;
pub const MODULUS: u16 = 337;
pub const MAX_BATCH: usize = 8;
pub const MAX_RULES: usize = 64;
pub const MAX_PAGES: usize = 64;
pub const MAX_BASE_PAGES: usize = 64;
pub const MAX_ARENAS: usize = 64;
pub const MAX_TOTAL_PAGES: usize = 1024;
pub const MAX_TOTAL_RULES: usize = 1024;
pub const PAGE_MAGIC: [u8; 2] = *b"NP";
pub const RULE_MAGIC: &[u8; 8] = b"QNRULE1\0";
pub const ROUTE_MAGIC: &[u8; 8] = b"QNROUT1\0";

pub fn high_of(scope: u8, name: &Name) -> High {
    [scope, name[0], name[1], name[2]]
}

pub fn suffix_of(name: &Name) -> Suffix {
    name[HIGH_BYTES..].try_into().unwrap()
}

pub fn name_of(high: High, suffix: &Suffix) -> Name {
    let mut name = [0u8; 16];
    name[..HIGH_BYTES].copy_from_slice(&high[1..]);
    name[HIGH_BYTES..].copy_from_slice(suffix);
    name
}

pub fn arena_hex(arena: High) -> String {
    format!("{:08x}", u32::from_be_bytes(arena))
}

pub fn route_name(arena: High, generation: u64) -> String {
    format!("rt-{}-{:016x}.bin", arena_hex(arena), generation)
}

pub fn rule_name(arena: High, generation: u64) -> String {
    format!("rl-{}-{:016x}.bin", arena_hex(arena), generation)
}

pub fn page_name(arena: High, id: u32) -> String {
    format!("pg-{}-{:08x}.bin", arena_hex(arena), id)
}

pub fn capsule_arena(c: &Capsule) -> Result<High> {
    need(matches!(c.scope, 1 | 2), "bad-scope")?;
    Ok(high_of(c.scope, &c.name))
}

pub fn capsule_answer(c: &Capsule) -> Result<Answer> {
    capsule_arena(c)?;
    Answer::from_capsule(c)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilePin {
    pub name: String,
    pub digest: [u8; 32],
    pub bytes: u64,
}

pub fn pin_bytes(pin: &FilePin) -> u64 {
    8 + pin.name.len() as u64 + 32 + 8
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    Route,
    Rule,
    Page,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageKind {
    Base = 1,
    Pack = 2,
}

impl PageKind {
    pub fn decode(raw: u8) -> Result<Self> {
        match raw {
            1 => Ok(Self::Base),
            2 => Ok(Self::Pack),
            _ => Err("page-kind"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Slot {
    pub suffix: Suffix,
    pub position: u64,
}

impl Slot {
    pub fn validate(self) -> Result<()> {
        need(self.position != 0, "zero-position")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MembershipPage {
    pub kind: PageKind,
    pub arena: High,
    pub slots: Vec<Slot>,
}

impl MembershipPage {
    pub fn new(kind: PageKind, arena: High, slots: Vec<Slot>) -> Result<Self> {
        need(!slots.is_empty() && slots.len() <= SLOTS, "page-slots")?;
        for slot in &slots {
            slot.validate()?;
        }
        need(
            slots.windows(2).all(|w| w[0].suffix < w[1].suffix),
            "page-order",
        )?;
        Ok(Self { kind, arena, slots })
    }
    pub fn encode(&self) -> Result<[u8; PAGE_BYTES]> {
        Self::new(self.kind, self.arena, self.slots.clone())?;
        let mut out = [0u8; PAGE_BYTES];
        out[0..2].copy_from_slice(&PAGE_MAGIC);
        out[2] = self.kind as u8;
        out[3] = self.slots.len() as u8;
        out[4..8].copy_from_slice(&self.arena);
        for (at, slot) in self.slots.iter().enumerate() {
            let start = HEADER + at * SLOT_BYTES;
            out[start..start + SUFFIX_BYTES].copy_from_slice(&slot.suffix);
            out[start + SUFFIX_BYTES..start + SLOT_BYTES]
                .copy_from_slice(&slot.position.to_le_bytes());
        }
        Ok(out)
    }
    pub fn decode(raw: &[u8; PAGE_BYTES]) -> Result<Self> {
        need(raw[0..2] == PAGE_MAGIC, "page-magic")?;
        let kind = PageKind::decode(raw[2])?;
        let count = usize::from(raw[3]);
        need((1..=SLOTS).contains(&count), "page-count")?;
        need(matches!(raw[4], 1 | 2), "page-scope")?;
        let arena: High = raw[4..8].try_into().unwrap();
        let used = HEADER + count * SLOT_BYTES;
        need(raw[used..].iter().all(|&b| b == 0), "page-padding")?;
        let mut slots = Vec::with_capacity(count);
        for chunk in raw[HEADER..used].as_chunks::<SLOT_BYTES>().0 {
            slots.push(Slot {
                suffix: chunk[..SUFFIX_BYTES].try_into().unwrap(),
                position: u64::from_le_bytes(chunk[SUFFIX_BYTES..].try_into().unwrap()),
            });
        }
        Self::new(kind, arena, slots)
    }
    pub fn find(&self, suffix: &Suffix) -> Option<u64> {
        self.slots
            .iter()
            .find_map(|s| (s.suffix == *suffix).then_some(s.position))
    }
    pub fn matches(&self, rule: &Rule) -> bool {
        self.slots.iter().any(|slot| rule.matches(&slot.suffix))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageRef {
    pub id: u32,
    pub digest: [u8; 32],
}

impl PageRef {
    pub fn pin(&self, arena: High) -> FilePin {
        FilePin {
            name: page_name(arena, self.id),
            digest: self.digest,
            bytes: PAGE_BYTES as u64,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rule {
    pub source: u32,
    pub coeff: u32,
    pub dest: u32,
}

impl Rule {
    pub fn from_coordinate(source: u32, dest: u32, a: u16, value: u16) -> Result<Self> {
        need(a < MODULUS && value < MODULUS, "rule-coordinate")?;
        let coeff = u32::from(a) * u32::from(MODULUS) + u32::from(value);
        Ok(Self {
            source,
            coeff,
            dest,
        })
    }
    pub fn validate(self) -> Result<()> {
        need(self.source != 0 && self.dest != 0, "rule-id")?;
        let modulus = u32::from(MODULUS);
        let a = self.coeff / modulus;
        let value = self.coeff % modulus;
        need(a < modulus && value < modulus, "rule-coordinate")?;
        Ok(())
    }
    pub fn coordinate(self) -> (u16, u16) {
        let modulus = u32::from(MODULUS);
        ((self.coeff / modulus) as u16, (self.coeff % modulus) as u16)
    }
    pub fn matches(self, suffix: &Suffix) -> bool {
        let (a, value) = self.coordinate();
        super::twine::eval(suffix, a) == value
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuleFile {
    pub arena: High,
    pub rules: Vec<Rule>,
}

impl RuleFile {
    pub fn encode(&self) -> Result<Vec<u8>> {
        need(self.rules.len() <= MAX_RULES, "rule-cap")?;
        let mut out = vec![0u8; RULE_HEADER + self.rules.len() * RULE_BYTES];
        out[..8].copy_from_slice(RULE_MAGIC);
        out[8..12].copy_from_slice(&self.arena);
        out[12..14].copy_from_slice(&(self.rules.len() as u16).to_le_bytes());
        for (i, rule) in self.rules.iter().enumerate() {
            rule.validate()?;
            let at = RULE_HEADER + i * RULE_BYTES;
            out[at..at + 4].copy_from_slice(&rule.source.to_le_bytes());
            out[at + 4..at + 8].copy_from_slice(&rule.coeff.to_le_bytes());
            out[at + 8..at + 12].copy_from_slice(&rule.dest.to_le_bytes());
        }
        Ok(out)
    }
    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() >= RULE_HEADER, "rule-length")?;
        need(&raw[..8] == RULE_MAGIC, "rule-magic")?;
        need(
            matches!(raw[8], 1 | 2) && raw[14..16].iter().all(|&b| b == 0),
            "rule-padding",
        )?;
        let count = usize::from(u16::from_le_bytes(raw[12..14].try_into().unwrap()));
        need(
            count <= MAX_RULES && raw.len() == RULE_HEADER + count * RULE_BYTES,
            "rule-length",
        )?;
        let mut rules = Vec::with_capacity(count);
        for chunk in raw[RULE_HEADER..].as_chunks::<RULE_BYTES>().0 {
            let rule = Rule {
                source: u32::from_le_bytes(chunk[..4].try_into().unwrap()),
                coeff: u32::from_le_bytes(chunk[4..8].try_into().unwrap()),
                dest: u32::from_le_bytes(chunk[8..12].try_into().unwrap()),
            };
            rule.validate()?;
            rules.push(rule);
        }
        Ok(Self {
            arena: raw[8..12].try_into().unwrap(),
            rules,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BasePin {
    pub cut: Suffix,
    pub page: PageRef,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouteFile {
    pub arena: High,
    pub generation: u64,
    pub next_page: u32,
    pub base: Vec<BasePin>,
    pub packs: Vec<PageRef>,
    pub rule_digest: [u8; 32],
    pub rule_bytes: u64,
    pub rule_count: u16,
}

impl RouteFile {
    pub fn rule_pin(&self) -> FilePin {
        FilePin {
            name: rule_name(self.arena, self.generation),
            digest: self.rule_digest,
            bytes: self.rule_bytes,
        }
    }
    pub fn live_pages(&self) -> usize {
        self.base.len() + self.packs.len()
    }
    pub fn validate(&self) -> Result<()> {
        need(
            (1..=MAX_BASE_PAGES).contains(&self.base.len()),
            "base-count",
        )?;
        need(self.live_pages() <= MAX_PAGES, "page-cap")?;
        need(self.next_page != 0, "next-page")?;
        let mut ids = BTreeSet::new();
        for (i, base) in self.base.iter().enumerate() {
            need(
                base.page.id != 0 && base.page.id < self.next_page,
                "page-id",
            )?;
            need(ids.insert(base.page.id), "page-id")?;
            if i > 0 {
                need(self.base[i - 1].cut < base.cut, "base-cut")?;
                need(self.base[i - 1].page.id < base.page.id, "base-id")?;
            }
        }
        for (i, pack) in self.packs.iter().enumerate() {
            need(pack.id != 0 && pack.id < self.next_page, "page-id")?;
            need(ids.insert(pack.id), "page-id")?;
            if i > 0 {
                need(self.packs[i - 1].id < pack.id, "pack-id")?;
            }
        }
        need(usize::from(self.rule_count) <= MAX_RULES, "rule-cap")?;
        need(
            self.rule_bytes == (RULE_HEADER + usize::from(self.rule_count) * RULE_BYTES) as u64,
            "rule-length",
        )?;
        Ok(())
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let size = 72 + self.base.len() * (SUFFIX_BYTES + 4 + 32) + self.packs.len() * 36;
        let mut out = vec![0u8; size];
        out[..8].copy_from_slice(ROUTE_MAGIC);
        out[8..12].copy_from_slice(&self.arena);
        out[12..20].copy_from_slice(&self.generation.to_le_bytes());
        out[20..24].copy_from_slice(&self.next_page.to_le_bytes());
        out[24..26].copy_from_slice(&(self.base.len() as u16).to_le_bytes());
        out[26..28].copy_from_slice(&(self.packs.len() as u16).to_le_bytes());
        out[28..30].copy_from_slice(&self.rule_count.to_le_bytes());
        out[32..64].copy_from_slice(&self.rule_digest);
        out[64..72].copy_from_slice(&self.rule_bytes.to_le_bytes());
        let mut at = 72;
        for base in &self.base {
            out[at..at + SUFFIX_BYTES].copy_from_slice(&base.cut);
            out[at + SUFFIX_BYTES..at + SUFFIX_BYTES + 4]
                .copy_from_slice(&base.page.id.to_le_bytes());
            out[at + SUFFIX_BYTES + 4..at + SUFFIX_BYTES + 36].copy_from_slice(&base.page.digest);
            at += SUFFIX_BYTES + 4 + 32;
        }
        for pack in &self.packs {
            out[at..at + 4].copy_from_slice(&pack.id.to_le_bytes());
            out[at + 4..at + 36].copy_from_slice(&pack.digest);
            at += 36;
        }
        Ok(out)
    }
    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() >= 72, "route-length")?;
        need(&raw[..8] == ROUTE_MAGIC, "route-magic")?;
        need(
            matches!(raw[8], 1 | 2) && raw[30..32].iter().all(|&b| b == 0),
            "route-padding",
        )?;
        let base_count = usize::from(u16::from_le_bytes(raw[24..26].try_into().unwrap()));
        let pack_count = usize::from(u16::from_le_bytes(raw[26..28].try_into().unwrap()));
        let expected = 72 + base_count * (SUFFIX_BYTES + 4 + 32) + pack_count * 36;
        need(raw.len() == expected, "route-length")?;
        let mut at = 72;
        let mut base = Vec::with_capacity(base_count);
        for _ in 0..base_count {
            base.push(BasePin {
                cut: raw[at..at + SUFFIX_BYTES].try_into().unwrap(),
                page: PageRef {
                    id: u32::from_le_bytes(
                        raw[at + SUFFIX_BYTES..at + SUFFIX_BYTES + 4]
                            .try_into()
                            .unwrap(),
                    ),
                    digest: raw[at + SUFFIX_BYTES + 4..at + SUFFIX_BYTES + 36]
                        .try_into()
                        .unwrap(),
                },
            });
            at += SUFFIX_BYTES + 4 + 32;
        }
        let mut packs = Vec::with_capacity(pack_count);
        for _ in 0..pack_count {
            packs.push(PageRef {
                id: u32::from_le_bytes(raw[at..at + 4].try_into().unwrap()),
                digest: raw[at + 4..at + 36].try_into().unwrap(),
            });
            at += 36;
        }
        let route = Self {
            arena: raw[8..12].try_into().unwrap(),
            generation: u64::from_le_bytes(raw[12..20].try_into().unwrap()),
            next_page: u32::from_le_bytes(raw[20..24].try_into().unwrap()),
            base,
            packs,
            rule_digest: raw[32..64].try_into().unwrap(),
            rule_bytes: u64::from_le_bytes(raw[64..72].try_into().unwrap()),
            rule_count: u16::from_le_bytes(raw[28..30].try_into().unwrap()),
        };
        route.validate()?;
        Ok(route)
    }
    pub fn select_base(&self, suffix: &Suffix) -> usize {
        self.base
            .partition_point(|b| b.cut <= *suffix)
            .saturating_sub(1)
    }
    pub fn page_ref(&self, id: u32) -> Option<(PageRef, PageKind)> {
        if let Some(base) = self.base.iter().find(|b| b.page.id == id) {
            return Some((base.page, PageKind::Base));
        }
        self.packs
            .iter()
            .find(|p| p.id == id)
            .map(|p| (*p, PageKind::Pack))
    }
    pub fn validate_rules(&self, rules: &RuleFile) -> Result<()> {
        need(rules.arena == self.arena, "rule-arena")?;
        need(
            rules.rules.windows(2).all(|ab| ab[0].dest <= ab[1].dest),
            "rule-order",
        )?;
        need(
            rules.rules.len() == usize::from(self.rule_count),
            "rule-count",
        )?;
        for rule in &rules.rules {
            need(self.page_ref(rule.source).is_some(), "rule-source")?;
            let Some((_, dest_kind)) = self.page_ref(rule.dest) else {
                return Err("rule-dest");
            };
            need(dest_kind == PageKind::Pack, "rule-dest")?;
            need(rule.source < rule.dest, "rule-order")?;
        }
        Ok(())
    }
}
