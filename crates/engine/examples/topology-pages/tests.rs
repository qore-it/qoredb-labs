//! Focused tests for the page probe: generation, engine savings rule, packing
//! discipline, locator/guard identity and a real file round trip.

use crate::physical::{
    GUARDED_BYTES, LOCATOR_BYTES, Locator, PACKET_BYTES, Store, check_guard, guard_bytes,
    sha256_hex, write,
};
use crate::plan;
use crate::scheme::{self, MODES, Mode};
use crate::shapes::{COHORTS, PAGE_BYTES, PAGES, SHAPES, Shape, Source};
use crate::verify;

fn source(shape: Shape) -> Source {
    Source::generate(shape)
}

#[test]
fn plan_digest_is_frozen_and_shapes_agree() {
    let plan = plan::load().expect("frozen plan loads");
    assert_eq!(plan.sha256, plan::FROZEN_PLAN_SHA256);
    assert_eq!(plan.pages_per_shape, PAGES);
    assert_eq!(plan.cohorts, COHORTS);
    assert_eq!(plan.packet_bytes, PACKET_BYTES);
    assert_eq!(plan.guard_bytes, crate::physical::GUARD_BYTES);
    assert_eq!(plan.locator_bytes, LOCATOR_BYTES);
    let shapes: Vec<&str> = SHAPES.iter().map(|shape| shape.name()).collect();
    assert_eq!(plan.shapes, shapes);
}

#[test]
fn generation_is_deterministic_and_matches_the_declared_shapes() {
    for shape in SHAPES {
        let first = source(shape);
        let second = source(shape);
        assert_eq!(first.sha256(), second.sha256(), "{}", shape.name());
        assert_eq!(first.sha256().len(), 64);
        let expected_logs = match shape {
            Shape::Opaque => 0,
            Shape::Logs => PAGES,
            Shape::Blend => PAGES / 2,
            Shape::Shift => PAGES / 4,
        };
        assert_eq!(first.log_pages(), expected_logs, "{}", shape.name());
        for page in 0..PAGES {
            assert_eq!(first.page(page).len(), PAGE_BYTES);
            let cohort = page % COHORTS;
            assert!(cohort < COHORTS);
        }
    }
}

#[test]
fn blend_alternates_in_groups_of_four_and_shift_turns_once() {
    let blend = source(Shape::Blend);
    for chunk in 0..PAGES / 4 {
        let expected_log = chunk % 2 == 1;
        for offset in 0..4 {
            assert_eq!(
                Shape::Blend.log_page(chunk * 4 + offset),
                expected_log,
                "blend group {chunk}"
            );
        }
    }
    assert_eq!(blend.log_pages(), PAGES / 2);
    let shift = source(Shape::Shift);
    for page in 0..PAGES {
        assert_eq!(Shape::Shift.log_page(page), page < PAGES / 4);
    }
    assert_eq!(shift.log_pages(), PAGES / 4);
}

#[test]
fn encoding_uses_the_engine_minimum_saving_rule() {
    let opaque = source(Shape::Opaque);
    let logs = source(Shape::Logs);
    let opaque_packed = scheme::build(&opaque, Mode::Single).expect("opaque single");
    let logs_packed = scheme::build(&logs, Mode::Single).expect("logs single");
    assert_eq!(opaque_packed.lz4_blocks(), 0, "random pages must stay raw");
    assert_eq!(opaque_packed.raw_blocks(), PAGES);
    assert_eq!(logs_packed.lz4_blocks(), PAGES, "log pages compress");
    assert_eq!(logs_packed.raw_blocks(), 0);
    for block in &logs_packed.blocks {
        assert!(block.codec == 1);
        let plain = logs.page(block.pages[0]);
        let saved = plain.len() - block.bytes.len();
        assert!(
            saved >= qoredb::minimum_compression_savings(plain.len()),
            "saving {saved} is below the engine rule"
        );
    }
}

#[test]
fn packed_layout_is_deterministic_cohort_isolated_and_exact() {
    for shape in [Shape::Blend, Shape::Shift] {
        let source = source(shape);
        let first = scheme::build(&source, Mode::Packed).expect("packed");
        let second = scheme::build(&source, Mode::Packed).expect("packed");
        assert_eq!(first.page_lengths(), second.page_lengths());
        assert_eq!(first.packets.len(), second.packets.len());
        let checks = verify::packet_cohorts(&first).expect("cohort isolation");
        assert_eq!(checks, first.packets.len() as u64);
        let lengths = first.page_lengths();
        let total_used: u64 = lengths.iter().map(|len| *len as u64).sum();
        assert_eq!(total_used, first.used_bytes());
        for packet in &first.packets {
            assert!(packet.used <= PACKET_BYTES);
        }
        assert_eq!(first.reads(), PAGES as u64);
    }
}

#[test]
fn group4_charges_every_packet_of_the_block() {
    for shape in SHAPES {
        let source = source(shape);
        let layout = scheme::build(&source, Mode::Group4).expect("group4");
        assert_eq!(layout.blocks.len(), PAGES / 4);
        let blocks = layout.block_packets();
        let sum: u16 = blocks.iter().sum();
        assert_eq!(sum as usize, layout.packets.len());
        assert_eq!(layout.reads(), layout.packets.len() as u64 * 4);
        for block in &layout.blocks {
            assert_eq!(
                block.span as usize,
                block.bytes.len().div_ceil(PACKET_BYTES)
            );
        }
    }
}

#[test]
fn raw_and_single_charge_one_packet_per_page() {
    let source = source(Shape::Logs);
    for mode in [Mode::Raw, Mode::Single] {
        let layout = scheme::build(&source, mode).expect("page level");
        assert_eq!(layout.packets.len(), PAGES);
        assert_eq!(layout.reads(), PAGES as u64);
        for packet in &layout.packets {
            assert!(packet.used <= PACKET_BYTES);
        }
    }
}

#[test]
fn locator_round_trip_and_identity_tag() {
    let locator = Locator {
        packet: 7,
        offset: 1234,
        length: 2345,
        plain_len: PAGE_BYTES as u16,
        codec: 1,
        cohort: 2,
        span: 1,
        flags: 0,
        tag: 0xBEEF,
    };
    let raw = locator.to_bytes();
    assert_eq!(raw.len(), LOCATOR_BYTES);
    let back = Locator::from_bytes(&raw);
    assert_eq!(back.packet, 7);
    assert_eq!(back.offset, 1234);
    assert_eq!(back.length, 2345);
    assert_eq!(back.plain_len, PAGE_BYTES as u16);
    assert_eq!(back.codec, 1);
    assert_eq!(back.cohort, 2);
    assert_eq!(back.span, 1);
    assert_eq!(back.flags, 0);
    assert_eq!(back.tag, 0xBEEF);
}

#[test]
fn guard_rejects_payload_and_identity_tampering() {
    let payload = [7u8; PACKET_BYTES];
    let guard = guard_bytes(Shape::Logs, Mode::Packed, 3, 1, &payload);
    assert_eq!(guard.len(), crate::physical::GUARD_BYTES);
    check_guard(&guard, Shape::Logs, Mode::Packed, 3, 1, &payload).expect("guard accepts");

    let mut tampered = guard;
    tampered[12] ^= 0x80;
    assert!(check_guard(&tampered, Shape::Logs, Mode::Packed, 3, 1, &payload).is_err());

    let mut identity = guard;
    identity[8] = 2;
    assert!(check_guard(&identity, Shape::Logs, Mode::Packed, 3, 1, &payload).is_err());

    let mut wrong_mode = guard;
    wrong_mode[9] = Mode::Single.code();
    assert!(check_guard(&wrong_mode, Shape::Logs, Mode::Single, 3, 1, &payload).is_err());

    let mut wrong_shape = guard;
    wrong_shape[12] ^= 0x40;
    assert!(check_guard(&wrong_shape, Shape::Shift, Mode::Packed, 3, 1, &payload).is_err());

    let mut other_payload = payload;
    other_payload[0] ^= 1;
    assert!(check_guard(&guard, Shape::Logs, Mode::Packed, 3, 1, &other_payload).is_err());
}

#[test]
fn files_round_trip_with_negative_controls() {
    let dir = tempfile::tempdir().expect("temp dir");
    for (shape, mode) in [
        (Shape::Opaque, Mode::Raw),
        (Shape::Opaque, Mode::Packed),
        (Shape::Logs, Mode::Single),
        (Shape::Blend, Mode::Group4),
    ] {
        let source = source(shape);
        let layout = scheme::build(&source, mode).expect("layout");
        let written = write(dir.path(), shape, mode, &layout).expect("write");
        assert_eq!(written.pages_sha256.len(), 64);
        assert_eq!(written.locators_sha256.len(), 64);
        let store = Store::open(dir.path(), shape, mode, &written.locators_sha256).unwrap();
        let outcome = verify::run(&store, &layout, &source, &written).expect("verify");
        assert_eq!(outcome.pages, PAGES as u64);
        assert_eq!(outcome.packets, layout.reads());
        assert_eq!(outcome.controls.len(), 10);
        assert!(outcome.controls.iter().all(|control| control.rejected));
    }
}

#[test]
fn packet_payloads_stay_inside_the_file_and_fill_the_packets() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = source(Shape::Shift);
    let layout = scheme::build(&source, Mode::Packed).expect("packed");
    let written = write(dir.path(), Shape::Shift, Mode::Packed, &layout).expect("write");
    let bytes = std::fs::read(&written.pages_path).expect("pages file");
    assert_eq!(bytes.len(), layout.packets.len() * GUARDED_BYTES);
    assert_eq!(
        written.pages_sha256,
        sha256_hex(&bytes),
        "written hash covers the packet file"
    );
    let locators = std::fs::read(&written.locators_path).expect("locator file");
    assert_eq!(locators.len(), PAGES * LOCATOR_BYTES);
    assert_eq!(written.locators_sha256, sha256_hex(&locators));
    let used: u64 = layout.used_bytes();
    let capacity = layout.packets.len() as u64 * PACKET_BYTES as u64;
    assert!(used <= capacity);
}

#[test]
fn every_mode_reports_the_declared_unit_count() {
    let source = source(Shape::Blend);
    for mode in MODES {
        let layout = scheme::build(&source, mode).expect("layout");
        let units = layout.blocks.len();
        assert_eq!(
            units,
            if mode == Mode::Group4 {
                PAGES / 4
            } else {
                PAGES
            }
        );
        assert_eq!(
            layout.cohort_packets().iter().sum::<u64>() as usize,
            layout.packets.len()
        );
    }
}
