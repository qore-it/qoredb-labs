//! Canonical variable-width ordinals, strings and SHA-256 digests.

use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    Truncated,
    Overflow,
    NonCanonical,
    InvalidUtf8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ordinal(pub u128);

impl Ordinal {
    pub const ZERO: Self = Self(0);

    pub fn checked_add(self, value: u128) -> Option<Self> {
        self.0.checked_add(value).map(Self)
    }

    pub fn checked_mul(self, value: u128) -> Option<Self> {
        self.0.checked_mul(value).map(Self)
    }
}

pub fn put_varint(mut value: u128, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

pub fn get_varint(bytes: &[u8], at: &mut usize) -> Result<u128, CodecError> {
    let mut value = 0u128;
    let mut shift = 0u32;
    let mut count = 0usize;
    loop {
        let byte = *bytes.get(*at).ok_or(CodecError::Truncated)?;
        *at += 1;
        count += 1;
        if count > 19 {
            return Err(CodecError::Overflow);
        }
        let payload = u128::from(byte & 0x7f);
        if shift == 126 {
            if payload > 3 {
                return Err(CodecError::Overflow);
            }
            value |= payload << 126;
        } else if shift < 126 {
            value |= payload << shift;
        } else {
            return Err(CodecError::Overflow);
        }
        if byte & 0x80 == 0 {
            if count > 1 && byte == 0 {
                return Err(CodecError::NonCanonical);
            }
            return Ok(value);
        }
        if count == 19 {
            return Err(CodecError::Overflow);
        }
        shift += 7;
    }
}

pub fn put_str(value: &str, out: &mut Vec<u8>) {
    put_varint(value.len() as u128, out);
    out.extend_from_slice(value.as_bytes());
}

pub fn get_str(bytes: &[u8], at: &mut usize) -> Result<String, CodecError> {
    let len = get_varint(bytes, at)?;
    let len = usize::try_from(len).map_err(|_| CodecError::Overflow)?;
    let end = at.checked_add(len).ok_or(CodecError::Overflow)?;
    if end > bytes.len() {
        return Err(CodecError::Truncated);
    }
    let value = std::str::from_utf8(&bytes[*at..end]).map_err(|_| CodecError::InvalidUtf8)?;
    *at = end;
    Ok(value.to_owned())
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub fn hex32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub fn unhex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    let bytes = text.as_bytes();
    for (index, slot) in out.iter_mut().enumerate() {
        let pair = std::str::from_utf8(&bytes[index * 2..index * 2 + 2]).ok()?;
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(out)
}
