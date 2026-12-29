//! Deterministic prepare/publication interleavings; no change to the serving path.
use super::*;

fn bounds() -> PageLimits {
    PageLimits {
        rows: 16,
        examined: 16,
        bytes: MAX_FRAME_BYTES,
    }
}

fn behind() -> (tempfile::TempDir, Store) {
    let (dir, mut store) = sample();
    let state = store.index_text(Some(1)).unwrap();
    assert_eq!((state.through, state.head), (1, 2));
    (dir, store)
}

fn publish(store: &mut Store, index: u64) {
    let req = group(&format!("racing-{index}"), &format!("middle item{index}"));
    let before = store.info().unwrap().head;
    let ack = store.commit(&req).unwrap();
    assert_eq!(ack.sequence, before + 1);
    assert_eq!(store.commit(&req).unwrap(), ack);
    assert_eq!(store.info().unwrap().head, before + 1);
}

fn exact(store: &Store, at: u64, path: SearchPath) {
    let cut = store.pin(Some(at)).unwrap();
    for selector in [SearchSelector::All, SearchSelector::One(Selector::Latest)] {
        let mut opts = SearchOptions {
            selector,
            ..Default::default()
        };
        let observed = store.search(cut, "middle", &opts).unwrap();
        opts.scan = true;
        let expected = store.search(cut, "middle", &opts).unwrap();
        assert_eq!(observed.path, path);
        assert_eq!(observed.items, expected.items);
        assert_eq!(observed.total_hits, expected.total_hits);
        assert_eq!(observed.documents, expected.documents);
        assert_eq!(observed.tokens, expected.tokens);
        assert_eq!(observed.next, expected.next);
    }
}

#[test]
fn spare_batch_capacity_does_not_guarantee_handoff() {
    let (dir, mut writer) = behind();
    for i in 0..32 {
        let prepared = TextBatch::prepare(&writer, bounds()).unwrap().unwrap();
        assert_eq!(prepared.transactions(), 1);
        publish(&mut writer, i);
        prepared.install(&mut writer).unwrap();
        let p = writer.text_progress().unwrap().unwrap();
        assert_eq!((p.head, p.through), (i + 3, i + 2));
        exact(&writer, p.through, SearchPath::Index);
        exact(&writer, p.head, SearchPath::Scan);
    }
    let quiet = TextBatch::prepare(&writer, bounds()).unwrap().unwrap();
    quiet.install(&mut writer).unwrap();
    publish(&mut writer, 32);
    drop(writer);
    let store = Store::open(dir.path().join("db"), StoreOptions::default()).unwrap();
    assert_eq!(store.text_progress().unwrap().unwrap().through, 35);
    exact(&store, 35, SearchPath::Index);
}

struct Prepared {
    original: TextBatch,
    snapshot: TextProgress,
    limits: PageLimits,
}

impl Prepared {
    fn read(reader: &Store, limits: PageLimits) -> Self {
        Self {
            original: TextBatch::prepare(reader, limits).unwrap().unwrap(),
            snapshot: reader.text_progress().unwrap().unwrap(),
            limits,
        }
    }

    // Exclusive access stands in for the serving writer guard. Replace at most
    // one overtaken batch, never the concurrent maintainer's watermark.
    fn install(self, writer: &mut Store) -> Result<bool> {
        let now = writer.text_progress()?.unwrap();
        let refresh = now.through == self.snapshot.through
            && now.head > self.snapshot.head
            && now.head - now.through <= self.limits.rows as u64;
        let batch = if refresh {
            TextBatch::prepare(writer, self.limits)?.unwrap()
        } else {
            self.original
        };
        assert!(batch.transactions() <= self.limits.rows);
        assert!(batch.decoded_bytes <= self.limits.bytes);
        batch.install(writer)?;
        Ok(refresh)
    }
}

#[test]
fn a_single_exclusive_refresh_can_close_a_bounded_racing_suffix() {
    for intervening in [1, 8, 15, 16] {
        let (dir, mut writer) = behind();
        let prepared = Prepared::read(&writer, bounds());
        for i in 0..intervening {
            publish(&mut writer, i);
        }
        let before = writer.info().unwrap();
        let refreshed = prepared.install(&mut writer).unwrap();
        assert_eq!(writer.info().unwrap(), before);
        let state = writer.text_progress().unwrap().unwrap();
        let fits = intervening < 16;
        assert_eq!((refreshed, state.complete), (fits, fits));
        assert_eq!(state.through, if fits { before.head } else { 2 });
        publish(&mut writer, intervening);
        drop(writer);
        let db = Store::open(dir.path().join("db"), StoreOptions::default()).unwrap();
        let state = db.text_progress().unwrap().unwrap();
        assert_eq!(state.through, if fits { state.head } else { 2 });
        exact(&db, 2, SearchPath::Index);
        exact(
            &db,
            state.head,
            if fits {
                SearchPath::Index
            } else {
                SearchPath::Scan
            },
        );
        db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
            .unwrap();
    }
}

#[test]
fn refresh_never_skips_an_oversized_or_already_advanced_tail() {
    let (_dir, mut writer) = behind();
    let prepared = Prepared::read(
        &writer,
        PageLimits {
            bytes: 4096,
            ..bounds()
        },
    );
    writer
        .commit(&group("big", &"middle ".repeat(1000)))
        .unwrap();
    assert!(prepared.install(&mut writer).unwrap());
    let state = writer.text_progress().unwrap().unwrap();
    assert_eq!((state.head, state.through), (3, 2));
    exact(&writer, 3, SearchPath::Scan);

    let stale = Prepared::read(&writer, bounds());
    writer.index_text(None).unwrap();
    publish(&mut writer, 1);
    assert!(matches!(stale.install(&mut writer), Err(Error::Invalid(_))));
    assert_eq!(writer.text_progress().unwrap().unwrap().through, 4);
    exact(&writer, 4, SearchPath::Index);
}
