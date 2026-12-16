//! Wire-model predictions for the generated single-put fixtures.
use super::StoreId;

pub(crate) fn body(
    id: StoreId,
    sequence: u64,
    request: &str,
    entity: &str,
    time: Option<i64>,
    parent: Option<u64>,
    payload: &str,
) -> Vec<u8> {
    let mut b = id.0.to_vec();
    b.extend(sequence.to_be_bytes());
    b.extend(1u16.to_be_bytes());
    b.extend((request.len() as u16).to_be_bytes());
    b.extend(request.as_bytes());
    b.push(4 * u8::from(time.is_some()) + 8 * u8::from(parent.is_some()));
    b.extend((entity.len() as u16).to_be_bytes());
    b.extend(entity.as_bytes());
    if let Some(t) = time {
        b.extend(t.to_be_bytes());
    }
    if let Some(p) = parent {
        b.extend(p.to_be_bytes());
        b.extend(0u16.to_be_bytes());
    }
    b.extend((payload.len() as u32).to_be_bytes());
    b.extend(payload.as_bytes());
    b
}

pub(crate) fn delta(parent: &[u8], child: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut dictionary = b"QAD1".to_vec();
    dictionary.extend_from_slice(parent);
    zstd::bulk::Compressor::with_dictionary(3, &dictionary)?.compress(child)
}
