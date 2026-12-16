//! Concurrent clients with separate pins, and growth of a real coded store.
use super::*;
use std::sync::Barrier;

const READERS: usize = 4;
const ROUNDS: u64 = 4;

#[test]
fn racing_readers_and_coded_growth_charge_each_lookup_once() {
    let payloads = versions();
    let dir = coded(&payloads);
    let root = dir.path();
    let mut server = serve_coded(
        root,
        FramePacking::Planned,
        false,
        TierReadMode::Frame,
        true,
    )
    .unwrap();
    let mut c = server.client();
    later(&mut c, 0);
    wait_through(&mut c, WIDTH as u64);
    wait_code(&mut c, WIDTH as u64);
    wait_proofs(&mut c, WIDTH as u64);
    let main = c.pin("main", None).unwrap();
    let early = c.pin("main", Some(WIDTH as u64)).unwrap();
    c.fork("readers", &early).unwrap();
    let branch = c.pin("readers", None).unwrap();

    // One request, then the identical request again: a retry pays in full.
    let proofs = Counts::of(&c.tier_proofs().unwrap());
    let child = dependent(&mut c, &main, WIDTH as u64);
    let per = Counts::of(&c.tier_proofs().unwrap()).since(proofs);
    assert_eq!(dependent(&mut c, &main, WIDTH as u64), child);
    // A branch cut that inherits the sealed prefix charges the same lookup.
    assert_eq!(dependent(&mut c, &branch, WIDTH as u64), child);
    assert_eq!(
        read(&mut c, &main, "plan/later/0", Selector::Latest),
        noise(400, 512)
    );
    let spent = Counts::of(&c.tier_proofs().unwrap()).since(proofs);
    assert_eq!(
        spent,
        per.scale(3),
        "only the three dependent reads were charged"
    );

    // Readers keep using the first range while the coded tier grows.
    let proofs = Counts::of(&c.tier_proofs().unwrap());
    let frames = c.tier_reads().unwrap().frame_reads;
    let code = c.tier_code().unwrap();
    let ranges = c.tier_reads().unwrap().info.external_ranges;
    let expected: &str = &payloads[1];
    let hot_text = noise(400, 512);
    let hot: &str = &hot_text;
    let barrier = Barrier::new(READERS + 1);
    let wait = &barrier;
    thread::scope(|scope| {
        let mut writer = server.client();
        scope.spawn(move || {
            wait.wait();
            for i in 0..9 {
                let key = format!("plan/grow/{i}");
                let text = noise(700 + i as u64, 512);
                write(
                    &mut writer,
                    &format!("grow{i}"),
                    &key,
                    &text,
                    200 + i as i64,
                );
            }
        });
        for _ in 0..READERS {
            let mut reader = server.client();
            let cut = reader.pin("main", None).unwrap();
            let inherited = reader.pin("readers", None).unwrap();
            scope.spawn(move || {
                wait.wait();
                for _ in 0..ROUNDS {
                    let hit = read(&mut reader, &cut, KEY, Selector::Exact(CHILD));
                    assert_eq!(hit, expected, "a retry is another request");
                    let hit = read(&mut reader, &cut, KEY, Selector::Exact(CHILD));
                    assert_eq!(hit, expected);
                    let hit = read(&mut reader, &inherited, KEY, Selector::Exact(CHILD));
                    assert_eq!(hit, expected);
                    let hit = read(&mut reader, &cut, "plan/later/0", Selector::Latest);
                    assert_eq!(hit, hot);
                }
            });
        }
    });
    wait_through(&mut c, 12);
    wait_code(&mut c, 12);
    wait_proofs(&mut c, 12);
    let grown = Counts::of(&c.tier_proofs().unwrap()).since(proofs);
    let lookups = 3 * READERS as u64 * ROUNDS;
    assert_eq!(grown, per.scale(lookups), "each request pays one lookup");
    assert_eq!(c.tier_reads().unwrap().frame_reads - frames, grown.frames.0);
    let shaped = c.tier_code().unwrap();
    assert!(
        shaped.created > code.created,
        "coded objects grew while serving"
    );
    assert!(c.tier_reads().unwrap().info.external_ranges > ranges);
    assert_eq!(shaped.available_mask, 0xff);
    assert_eq!(c.tier_reads().unwrap().info.external_through, 12);

    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, KEY, &payloads);
    assert_eq!(
        read(&mut c, &cut, "plan/grow/8", Selector::Latest),
        noise(708, 512)
    );
    server.stop();
}
