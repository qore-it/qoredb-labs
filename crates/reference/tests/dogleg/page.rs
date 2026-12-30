//! A known region anchor authenticates one parent. Only one child is
//! read, including on a miss. The builder is not used during lookup.
use super::map::Map;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const CHILDREN: usize = 8;
pub const SLOTS: usize = 21;
const HEADER: usize = 16;
const ENTRY: usize = 40;
type Sector = [u8; 512];
type Label = [u8; 16];
type Seal = [u8; 32];

fn child(index: usize, region: u64) -> Sector {
    let mut page = [0; 512];
    page[..8].copy_from_slice(&(index as u64).to_le_bytes());
    for (j, row) in page[8..].as_chunks_mut::<24>().0.iter_mut().enumerate() {
        let pos = (region - 1) * (2 * CHILDREN * SLOTS) as u64 + (index * SLOTS + j + 1) as u64;
        row[..16].copy_from_slice(&u128::from(pos).to_be_bytes());
        row[16..].copy_from_slice(&pos.to_le_bytes());
    }
    page
}

fn build(pages: &[Sector], region: u64) -> (Vec<u8>, Value) {
    let n = pages.len();
    let mut rows = Vec::new();
    let mut bytes = Vec::from(*b"DOG1");
    bytes.extend_from_slice(&region.to_le_bytes());
    bytes.extend_from_slice(&(n as u16).to_le_bytes());
    for (i, page) in pages.iter().enumerate() {
        for entry in page[8..].as_chunks::<24>().0 {
            rows.push((entry[..16].to_vec(), i as u8));
        }
    }
    let route = Map::build(&rows, n as u8).unwrap();
    let encoded = route.encode();
    bytes.extend_from_slice(&(encoded.len() as u16).to_le_bytes());
    assert_eq!(bytes.len(), HEADER);
    bytes.extend_from_slice(&encoded);
    for (i, page) in pages.iter().enumerate() {
        bytes.extend_from_slice(&(i as u64).to_le_bytes());
        bytes.extend_from_slice(&Sha256::digest(page));
    }
    let width = usize::BITS - (n - 1).leading_zeros();
    let cells = 3 * ((7 * rows.len()).div_ceil(15)).max(8);
    assert_eq!(route.cells(), cells);
    assert_eq!(encoded.len(), 20 + (cells * width as usize).div_ceil(8));
    let report = json!({"children":n,"members":rows.len(),"map_bytes":encoded.len(),
        "parent_bytes":bytes.len(),"seed_attempts":route.attempts(),"cells":cells});
    (bytes, report)
}

pub(super) fn fixture(region: u64) -> Vec<Sector> {
    let mut pages = (0..CHILDREN).map(|i| child(i, region)).collect::<Vec<_>>();
    let (mut parent, _) = build(&pages, region);
    assert!(parent.len() <= 512);
    parent.resize(512, 0);
    pages.insert(0, parent.try_into().unwrap());
    pages
}

pub(super) fn find(
    parent: &Sector,
    trusted: &Seal,
    region: u64,
    name: Label,
    read: impl FnOnce(usize) -> Option<Sector>,
) -> Result<Option<u64>, &'static str> {
    let got: Seal = Sha256::digest(parent).into();
    if &got != trusted || &parent[..4] != b"DOG1" || parent[4..12] != region.to_le_bytes() {
        return Err("unselected");
    }
    let n = u16::from_le_bytes(parent[12..14].try_into().unwrap()) as usize;
    let size = u16::from_le_bytes(parent[14..16].try_into().unwrap()) as usize;
    let used = HEADER + size + ENTRY * n;
    if n == 0 || used > 512 || parent[used..].iter().any(|&b| b != 0) {
        return Err("shape");
    }
    let map = Map::decode(&parent[HEADER..HEADER + size]).map_err(|_| "map")?;
    if usize::from(map.runs()) != n {
        return Err("fanout");
    }
    let at = HEADER + size + ENTRY * usize::from(map.get(&name));
    let id = u64::from_le_bytes(parent[at..at + 8].try_into().unwrap());
    let raw = read(id as usize).ok_or("absent page")?;
    let seal: Seal = Sha256::digest(raw).into();
    if raw[..8] != id.to_le_bytes() || parent[at + 8..at + ENTRY] != seal {
        return Err("child mismatch");
    }
    Ok(raw[8..]
        .as_chunks::<24>()
        .0
        .iter()
        .find(|row| row[..16] == name)
        .map(|row| u64::from_le_bytes(row[16..].try_into().unwrap())))
}

pub fn verify() -> Value {
    let mut rows = vec![];
    let (mut hits, mut misses) = (0, 0);
    for n in 1..=CHILDREN + 1 {
        let pages = (0..n).map(|i| child(i, 1)).collect::<Vec<_>>();
        let (mut raw, report) = build(&pages, 1);
        rows.push(report);
        if n > CHILDREN {
            assert!(raw.len() > 512);
            break;
        }
        assert!(raw.len() <= 512);
        raw.resize(512, 0);
        let sector: Sector = raw.try_into().unwrap();
        let seal: Seal = Sha256::digest(sector).into();
        let members = n * SLOTS;
        for i in 1..=2 * members {
            let name = (i as u128).to_be_bytes();
            let got = find(&sector, &seal, 1, name, |p| pages.get(p).copied()).unwrap();
            assert_eq!(got, (i <= members).then_some(i as u64));
            if got.is_some() {
                hits += 1;
            } else {
                misses += 1;
            }
        }
        let miss = [0xff; 16];
        assert_eq!(find(&sector, &seal, 1, miss, |_| None), Err("absent page"));
        assert_eq!(
            find(&sector, &seal, 1, miss, |p| {
                let mut b = pages[p];
                b[511] ^= 1;
                Some(b)
            }),
            Err("child mismatch")
        );
        let mut wrong = sector;
        wrong[16] ^= 1;
        assert_eq!(
            find(&wrong, &seal, 1, miss, |_| unreachable!()),
            Err("unselected")
        );
    }
    json!({"rows":rows,"hits":hits,"misses":misses,"faults":3*CHILDREN})
}
