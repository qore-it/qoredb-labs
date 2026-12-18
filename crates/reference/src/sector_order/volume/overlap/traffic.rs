use super::*;

pub(in crate::sector_order::volume) struct Sample {
    read: u64,
    written: u64,
    own_read: u64,
}

impl Sample {
    pub(in crate::sector_order::volume) fn until(&self, end: Self) -> Result<[u64; 2]> {
        let read = end
            .read
            .checked_sub(self.read)
            .and_then(|d| d.checked_sub(self.own_read))
            .ok_or("rchar reset")?;
        let written = end.written.checked_sub(self.written).ok_or("wchar reset")?;
        Ok([read, written])
    }
}

pub(in crate::sector_order::volume) fn sample() -> Result<Sample> {
    parse(&io(fs::read_to_string("/proc/thread-self/io"))?)
}

fn parse(text: &str) -> Result<Sample> {
    let field = |key: &str| -> Result<u64> {
        let mut values = text.lines().filter_map(|l| l.strip_prefix(key));
        let value = values.next().ok_or("missing transfer counter")?;
        if values.next().is_some() {
            return Err("duplicate transfer counter".into());
        }
        value.trim().parse::<u64>().map_err(|e| e.to_string())
    };
    Ok(Sample {
        read: field("rchar:")?,
        written: field("wchar:")?,
        own_read: text.len() as u64,
    })
}

#[test]
fn exclude_only_the_first_sample_and_reject_resets() {
    let raw = "rchar: 5\nwchar: 17\n";
    let start = parse(raw).unwrap();
    let end = parse("wchar: 19\nrchar: 100\n").unwrap();
    assert_eq!(start.until(end).unwrap(), [95 - raw.len() as u64, 2]);
    assert!(start.until(parse(raw).unwrap()).is_err());
    assert!(start.until(parse("rchar: 90\nwchar: 16").unwrap()).is_err());
    assert!(parse("rchar: 0\nwchar: 1\nwchar: 2").is_err());
    assert!(parse("wchar: 0").is_err());
}
