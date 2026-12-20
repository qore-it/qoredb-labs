use super::*;
use crate::quorum::tests::fixture;

fn body_of(frame: &Slices, head: &Head) -> (Vec<u8>, Vec<u8>, [u8; 32]) {
    let (prefix, len, digest) = frame.compact_bind(head).unwrap();
    let mut body = Vec::with_capacity(len);
    body.extend_from_slice(&prefix);
    frame.append_data(&mut body);
    assert_eq!(body.len(), len);
    (prefix, body, digest)
}

#[test]
fn exact_coverage_and_canonical_content_precede_use() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net).unwrap();
        let mut inputs = vec![];
        for id in 1..=8 {
            let mut t = l.begin(0, 0, id).unwrap();
            t.put(id as u8, 9, "length:é").unwrap();
            inputs.push(t.input);
        }
        let frame = Slices::encode(&inputs).unwrap();
        let (restored, held) = frame.clone().verify(cfg.domain).unwrap();
        assert_eq!(restored, inputs);
        let mut changed = frame.clone();
        changed.lengths[0] -= 1;
        changed.lengths[1] += 1;
        assert!(changed.verify(cfg.domain).is_err());
        let mut padded_bad = frame.clone();
        padded_bad.data[0] = Arc::new(format!("{}\0", padded_bad.data[0]));
        assert!(padded_bad.verify(cfg.domain).is_err());
        let mut noncanonical = frame.clone();
        noncanonical.data[0] = Arc::new(format!(" {}", noncanonical.data[0]));
        noncanonical.lengths[0] += 1;
        noncanonical.stamp = padded_parts(&noncanonical.data).unwrap();
        assert!(noncanonical.verify(cfg.domain).is_err());
        let mut broken = frame.clone();
        broken.stamp.push('0');
        assert!(broken.verify(cfg.domain).is_err());
        assert!(frame.verify(StoreId([0; 16])).is_err());
        for choice in [
            Verdict::Committed,
            Verdict::ReadOnly,
            Verdict::Policy,
            Verdict::Conflict,
            Verdict::Exists,
        ] {
            let text = held.ballot(0, choice).unwrap();
            let cmd = decode_vote(&text, cfg.domain).unwrap();
            assert_eq!(cmd.request, inputs[0].command_request(choice, true));
            assert_eq!(text.len(), 71 + held.input(0).0.len());
            assert!(decode_vote(&(text + " "), cfg.domain).is_err());
        }
    });
}

#[test]
fn compact_body_preserves_escaped_canonical_inputs_and_owned_copies() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net).unwrap();
        let values = [
            "quote:\" slash:\\ newline:\n unicode:é",
            "tab:\t nul:control?",
            "plain",
            "back\\slash",
            "\"\"\"",
            "unicode:é",
            "line\nreturn",
            "last",
        ];
        let mut inputs = vec![];
        for (i, value) in values.into_iter().enumerate() {
            let mut t = l.begin(0, 0, 20 + i as u64).unwrap();
            t.put((i + 1) as u8, 7, value).unwrap();
            inputs.push(t.input);
        }
        let frame = Slices::encode(&inputs).unwrap();
        let old = serde_json::to_string(&frame).unwrap();
        let concat: String = frame.data.iter().map(|p| p.as_str()).collect();
        let expected = format!(
            "{{\"lengths\":{},\"stamp\":{},\"data\":{}}}",
            serde_json::to_string(&frame.lengths).unwrap(),
            serde_json::to_string(&frame.stamp).unwrap(),
            serde_json::to_string(&concat).unwrap()
        );
        assert_eq!(old, expected);
        let reparsed: Slices = serde_json::from_str(&old).unwrap();
        let (restored, held) = reparsed.verify(cfg.domain).unwrap();
        assert_eq!(restored, inputs);
        let head = l.head().clone();
        let (prefix, body, digest) = body_of(&frame, &head);
        assert_eq!(&body[..prefix.len()], prefix.as_slice());
        assert_eq!(
            Sha256::digest(&body).as_slice(),
            digest.as_slice(),
            "segmented body digest"
        );
        let (decoded_head, decoded) = Slices::decode_compact(&body).unwrap();
        assert_eq!(decoded_head, head);
        assert!(!Arc::ptr_eq(&decoded.data[0], &frame.data[0]));
        assert_eq!(decoded.data[0].as_str(), frame.data[0].as_str());
        assert_eq!(decoded.stamp, frame.stamp);
        assert_eq!(held.stamp(), decoded.stamp);
        let (again, held_decoded) = decoded.verify(cfg.domain).unwrap();
        assert_eq!(again, inputs);
        assert_eq!(held_decoded.stamp(), held.stamp());
        assert_ne!(held_decoded.input(0).0.as_ptr(), held.input(0).0.as_ptr());
    });
}

#[test]
fn compact_decoder_rejects_changed_magic_head_lengths_digest_and_bytes() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net).unwrap();
        let mut inputs = vec![];
        for id in 1..=8 {
            let mut t = l.begin(0, 0, 40 + id).unwrap();
            t.put(id as u8, 9, "x\"y").unwrap();
            inputs.push(t.input);
        }
        let frame = Slices::encode(&inputs).unwrap();
        let head = l.head().clone();
        let (_, body, _) = body_of(&frame, &head);
        assert!(Slices::decode_compact(&body).is_ok());
        let mut bad = body.clone();
        bad[0] = b'X';
        assert!(Slices::decode_compact(&bad).is_err());
        assert!(Slices::decode_compact(&body[..5]).is_err());
        let mut bad = body.clone();
        let head_len = usize::from(u16::from_be_bytes([bad[4], bad[5]]));
        bad[4..6].copy_from_slice(&((head_len as u16) - 1).to_be_bytes());
        assert!(Slices::decode_compact(&bad).is_err());
        let mut bad = body.clone();
        let at = 6 + head_len;
        bad[at + 1] ^= 1;
        assert!(Slices::decode_compact(&bad).is_err());
        let mut bad = body.clone();
        let at = 6 + head_len + 2 * WIDTH;
        bad[at] = b'g';
        assert!(Slices::decode_compact(&bad).is_err());
        let mut bad = body.clone();
        let last = bad.len() - 1;
        bad[last] = 0xff;
        assert!(Slices::decode_compact(&bad).is_err());
        // Alternative noncanonical head object spelling is refused.
        let head_json = canonical(&head).unwrap();
        let altered = format!(
            "{{\"slot\":{},\"digest\":{},\"policy\":{}}}",
            head.slot,
            serde_json::to_string(&head.digest).unwrap(),
            head.policy
        );
        assert_ne!(altered.as_bytes(), head_json.as_slice());
        let mut body2 = Vec::new();
        body2.extend_from_slice(MAGIC);
        body2.extend_from_slice(&(altered.len() as u16).to_be_bytes());
        body2.extend_from_slice(altered.as_bytes());
        body2.extend_from_slice(&body[6 + head_len..]);
        assert!(Slices::decode_compact(&body2).is_err());
    });
}
