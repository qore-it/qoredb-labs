use super::*;
use crate::StoreId;

fn config(design: Design) -> Config {
    Config {
        domain: StoreId([0x5a; 16]),
        generation: 9,
        design,
        placement: [0, 2, 1],
    }
}

fn template(config: Config, member: u8, term: u64) -> Packet {
    Packet {
        config,
        member,
        term,
        call: Call::Inspect,
    }
}

fn request(config: Config, member: u8, term: u64, session: u64, round: u64) -> [u8; 64] {
    header(&template(config, member, term), member, session, round, 1).unwrap()
}

fn status(config: Config, member: u8, term: u64, digest: &str) -> Status {
    Status {
        config,
        member,
        term,
        head: Head {
            slot: 42,
            digest: digest.to_owned(),
            policy: 7,
        },
        accepted: None,
        enrollment: None,
        volumes: Some([StoreId([1; 16]), StoreId([2; 16])]),
        bands: None,
        body_log: None,
        catalog: None,
    }
}

fn envelope(config: Config, member: u8, term: u64, value: Result<Value>) -> Response {
    Response {
        member,
        config,
        term,
        value,
    }
}

#[test]
fn header_inspect_and_reply_roundtrip_canonical_layout() {
    for (design, byte) in [
        (Design::Complete, 1),
        (Design::Detached, 2),
        (Design::Participant, 3),
    ] {
        let config = config(design);
        let head = header(&template(config, 0, 5), 2, 11, 13, 1).unwrap();
        assert_eq!(&head[..4], b"QD67");
        assert_eq!(head[4], 1);
        assert_eq!(head[5], 2);
        assert_eq!(head[6], byte);
        assert_eq!(head[7], 0);
        assert_eq!(&head[8..24], &config.domain.0);
        assert_eq!(&head[24..32], &config.generation.to_be_bytes());
        assert_eq!(&head[32..35], &config.placement);
        assert!(head[35..40].iter().all(|&b| b == 0));
        assert_eq!(&head[40..48], &5u64.to_be_bytes());
        assert_eq!(&head[48..56], &11u64.to_be_bytes());
        assert_eq!(&head[56..64], &13u64.to_be_bytes());
        let packet = inspect(&head).unwrap();
        assert_eq!(packet.config, config);
        assert_eq!(packet.member, 2);
        assert_eq!(packet.term, 5);
        assert!(matches!(packet.call, Call::Inspect));

        let digest = digest("head");
        let expected = envelope(
            config,
            2,
            5,
            Ok(Value::Status(status(config, 2, 5, &digest), 9)),
        );
        let bytes = reply(&head, &expected).unwrap().unwrap();
        assert_eq!(&bytes[..4], b"QD67");
        assert_eq!(bytes[4], 2);
        assert_eq!(&bytes[5..64], &head[5..64]);
        assert_eq!(&bytes[64..72], &42u64.to_be_bytes());
        assert_eq!(&bytes[72..80], &7u64.to_be_bytes());
        assert_eq!(&bytes[80..112], &raw_digest(&digest).unwrap());
        assert_eq!(&bytes[112..128], &[1; 16]);
        assert_eq!(&bytes[128..144], &[2; 16]);
        assert_eq!(&bytes[144..152], &9u64.to_be_bytes());
        assert!(bytes[152..160].iter().all(|&b| b == 0));
        let received = receive(&head, &bytes).unwrap();
        assert_eq!(encode(&received).unwrap(), encode(&expected).unwrap());
    }
}

#[test]
fn header_validates_fields_and_accepts_opcode_range() {
    let config = config(Design::Complete);
    for opcode in 2..=5 {
        let head = header(&template(config, 0, 1), 1, 2, 3, opcode).unwrap();
        assert_eq!(head[4], opcode);
        assert_eq!(inspect(&head).unwrap_err(), Failure::Invalid);
    }
    for opcode in [0, 6] {
        assert_eq!(
            header(&template(config, 0, 1), 1, 2, 3, opcode).unwrap_err(),
            Failure::Invalid
        );
    }
    for member in [3, 255] {
        assert_eq!(
            header(&template(config, 0, 1), member, 2, 3, 1).unwrap_err(),
            Failure::Invalid
        );
    }
    assert_eq!(
        header(&template(config, 3, 1), 0, 2, 3, 1).unwrap_err(),
        Failure::Invalid
    );
    assert_eq!(
        header(&template(config, 0, 0), 1, 2, 3, 1).unwrap_err(),
        Failure::Invalid
    );
    assert_eq!(
        header(&template(config, 0, 1), 1, 0, 3, 1).unwrap_err(),
        Failure::Invalid
    );
    assert_eq!(
        header(&template(config, 0, 1), 1, 2, 0, 1).unwrap_err(),
        Failure::Invalid
    );
    let zero_generation = Config {
        generation: 0,
        ..config
    };
    assert_eq!(
        header(&template(zero_generation, 0, 1), 1, 2, 3, 1).unwrap_err(),
        Failure::Invalid
    );
    let duplicate = Config {
        placement: [4, 4, 5],
        ..config
    };
    assert_eq!(
        header(&template(duplicate, 0, 1), 1, 2, 3, 1).unwrap_err(),
        Failure::Invalid
    );
}

#[test]
fn inspect_rejects_malformed_requests() {
    let config = config(Design::Detached);
    let good = request(config, 0, 3, 4, 5);
    assert!(inspect(&good).is_ok());
    for (at, replacement) in [
        (0, b'X'),
        (3, b'8'),
        (4, 0),
        (4, 2),
        (5, 3),
        (6, 0),
        (6, 4),
        (7, 1),
        (31, 0),
        (32, 2),
        (35, 1),
        (39, 1),
        (47, 0),
        (55, 0),
        (63, 0),
    ] {
        let mut bytes = good;
        bytes[at] = replacement;
        assert_eq!(inspect(&bytes).unwrap_err(), Failure::Invalid);
    }
    assert_eq!(
        inspect(&request(config, 0, 1, 1, 1)).unwrap().config.domain,
        config.domain
    );
}

#[test]
fn reply_rejects_invalid_envelopes_and_fallbacks_preserve_state() {
    let config = config(Design::Participant);
    let request = request(config, 1, 7, 8, 9);
    let digest = digest("head");
    let valid = envelope(
        config,
        1,
        7,
        Ok(Value::Status(status(config, 1, 7, &digest), 0)),
    );
    assert!(reply(&request, &valid).unwrap().is_some());

    let wrong_member = envelope(
        config,
        2,
        7,
        Ok(Value::Status(status(config, 1, 7, &digest), 0)),
    );
    assert_eq!(
        reply(&request, &wrong_member).unwrap_err(),
        Failure::Invalid
    );
    let other_domain = Config {
        domain: StoreId([0x5b; 16]),
        ..config
    };
    let wrong_domain = envelope(
        other_domain,
        1,
        7,
        Ok(Value::Status(status(other_domain, 1, 7, &digest), 0)),
    );
    assert_eq!(
        reply(&request, &wrong_domain).unwrap_err(),
        Failure::Invalid
    );
    let wrong_term = envelope(
        config,
        1,
        8,
        Ok(Value::Status(status(config, 1, 8, &digest), 0)),
    );
    assert_eq!(reply(&request, &wrong_term).unwrap_err(), Failure::Invalid);
    for (member, term, config) in [(2, 7, config), (1, 8, config), (1, 7, other_domain)] {
        let mismatched_status = envelope(
            config,
            1,
            7,
            Ok(Value::Status(status(config, member, term, &digest), 0)),
        );
        assert_eq!(
            reply(&request, &mismatched_status).unwrap_err(),
            Failure::Invalid
        );
    }
    for bad_digest in [
        digest.to_ascii_uppercase(),
        digest[..63].to_owned(),
        format!("{digest}0"),
        format!("g{}", &digest[1..]),
    ] {
        let bad = envelope(
            config,
            1,
            7,
            Ok(Value::Status(status(config, 1, 7, &bad_digest), 0)),
        );
        assert_eq!(reply(&request, &bad).unwrap_err(), Failure::Invalid);
    }

    let no_volumes = envelope(
        config,
        1,
        7,
        Ok(Value::Status(
            Status {
                volumes: None,
                ..status(config, 1, 7, &digest)
            },
            0,
        )),
    );
    assert_eq!(reply(&request, &no_volumes).unwrap(), None);
    let body_log = envelope(
        config,
        1,
        7,
        Ok(Value::Status(
            Status {
                body_log: Some(StoreId([9; 16])),
                ..status(config, 1, 7, &digest)
            },
            0,
        )),
    );
    assert_eq!(reply(&request, &body_log).unwrap(), None);
    let next = Head {
        slot: 43,
        digest: super::digest("next"),
        policy: 8,
    };
    let accepted = Accepted {
        term: 7,
        next: next.clone(),
        prefix: Some(vec![next]),
    };
    let voted = envelope(
        config,
        1,
        7,
        Ok(Value::Status(
            Status {
                accepted: Some(accepted),
                ..status(config, 1, 7, &digest)
            },
            0,
        )),
    );
    assert_eq!(reply(&request, &voted).unwrap(), None);
    assert!(encode(&voted).unwrap().contains("\"accepted\""));
    let unsupported = envelope(
        config,
        1,
        7,
        Ok(Value::Voted(Head {
            slot: 1,
            digest: super::digest("voted"),
            policy: 0,
        })),
    );
    assert_eq!(reply(&request, &unsupported).unwrap(), None);
    let failure = envelope(config, 1, 7, Err(Failure::Stale));
    assert_eq!(reply(&request, &failure).unwrap(), None);
    let bad_failure = envelope(config, 1, 8, Err(Failure::Stale));
    assert_eq!(reply(&request, &bad_failure).unwrap_err(), Failure::Invalid);
}

#[test]
fn receive_rejects_wrong_ticket_member_domain_term_and_reserved() {
    let config = config(Design::Complete);
    let base = request(config, 0, 5, 6, 7);
    let digest = digest("head");
    let bytes = reply(
        &base,
        &envelope(
            config,
            0,
            5,
            Ok(Value::Status(status(config, 0, 5, &digest), 3)),
        ),
    )
    .unwrap()
    .unwrap();

    for changed in [
        request(config, 0, 5, 6, 8),
        request(config, 0, 5, 60, 7),
        request(config, 1, 5, 6, 7),
        request(
            Config {
                domain: StoreId([0x5b; 16]),
                ..config
            },
            0,
            5,
            6,
            7,
        ),
        request(config, 0, 6, 6, 7),
    ] {
        assert_eq!(receive(&changed, &bytes).unwrap_err(), Failure::Invalid);
    }
    let mut tampered = bytes;
    tampered[4] = 1;
    assert_eq!(receive(&base, &tampered).unwrap_err(), Failure::Invalid);
    tampered[4] = 3;
    assert_eq!(receive(&base, &tampered).unwrap_err(), Failure::Invalid);
    for at in [0, 5, 6, 7, 8, 24, 32, 35, 40, 48, 56] {
        let mut tampered = bytes;
        tampered[at] ^= 1;
        assert_eq!(receive(&base, &tampered).unwrap_err(), Failure::Invalid);
    }
    for at in 152..160 {
        let mut tampered = bytes;
        tampered[at] = 1;
        assert_eq!(receive(&base, &tampered).unwrap_err(), Failure::Invalid);
    }

    let mut changed = bytes;
    changed[64..72].copy_from_slice(&123u64.to_be_bytes());
    changed[72..80].copy_from_slice(&456u64.to_be_bytes());
    changed[80..112].fill(0xab);
    changed[112..128].fill(0xcd);
    changed[128..144].fill(0xef);
    changed[144..152].copy_from_slice(&789u64.to_be_bytes());
    let response = receive(&base, &changed).unwrap();
    let Ok(Value::Status(status, replayed)) = response.value else {
        panic!("expected status");
    };
    assert_eq!(status.head.slot, 123);
    assert_eq!(status.head.policy, 456);
    assert_eq!(status.head.digest, "ab".repeat(32));
    assert_eq!(
        status.volumes,
        Some([StoreId([0xcd; 16]), StoreId([0xef; 16])])
    );
    assert_eq!(replayed, 789);
    assert!(status.accepted.is_none());
    assert!(status.enrollment.is_none());
    assert!(status.bands.is_none());
    assert!(status.body_log.is_none());
    assert!(status.catalog.is_none());
}
