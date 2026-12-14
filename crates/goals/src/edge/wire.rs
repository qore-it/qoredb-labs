pub fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

pub fn pair(bytes: &[u8], at: usize) -> usize {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize
}

pub fn put(dst: &mut Vec<u8>, v: usize) {
    dst.extend_from_slice(&(v as u16).to_le_bytes());
}
