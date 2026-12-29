//! Isolated release-test fixture. Neither activation nor telemetry exists in `qoredb`.
use super::*;
use crate::{
    Error, StoreOptions,
    service::{Server, ServerOptions},
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

const CACHE: usize = 512 << 20;
const ROWS: usize = 16;
mod stress;

#[derive(Serialize)]
struct Event {
    previous: u64,
    snapshot: u64,
    locked_head: u64,
    original_rows: usize,
    original_bytes: usize,
    refreshed: bool,
    installed_rows: usize,
    installed_bytes: usize,
    prepare_ns: u64,
    wait_ns: u64,
    select_ns: u64,
    install_ns: u64,
    hold_ns: u64,
}

pub(in crate::service) struct Probe {
    refresh: bool,
    events: Mutex<Vec<Event>>,
}

fn ns(start: Instant, end: Instant) -> u64 {
    u64::try_from(end.duration_since(start).as_nanos()).expect("bounded trial")
}

impl Probe {
    pub(super) fn publish(&self, db: &Database, batch: Batch, started: Instant) -> Result<bool> {
        self.publish_when_locked(db, batch, |waiting| ns(started, waiting), |_| {})
    }

    fn publish_when_locked(
        &self,
        db: &Database,
        batch: Batch,
        preparation: impl FnOnce(Instant) -> u64,
        on_lock: impl FnOnce(Instant),
    ) -> Result<bool> {
        let Batch::Text(original) = batch else {
            return Err(Error::Invalid(
                "unexpected time backfill in handoff experiment",
            ));
        };
        let (previous, snapshot) = original.snapshot();
        let original_rows = original.transactions();
        let original_bytes = original.decoded_bytes;
        let waiting = Instant::now();
        let mut writer = db.writer()?;
        let locked = Instant::now();
        if db.stopping() {
            return Ok(false);
        }
        on_lock(locked);
        let limits = PageLimits {
            rows: ROWS,
            examined: ROWS,
            bytes: MAX_FRAME_BYTES,
        };
        let (selected, locked_head, refreshed) =
            original.select_locked(&mut writer, limits, self.refresh)?;
        let installed_rows = selected.transactions();
        let installed_bytes = selected.decoded_bytes;
        if db.stopping() {
            return Ok(false);
        }
        let installing = Instant::now();
        let prepare_ns = preparation(waiting);
        Batch::Text(selected).install(&mut writer, &db.maintenance, prepare_ns / 1000)?;
        let installed = Instant::now();
        drop(writer);
        let released = Instant::now();
        // Avoid file IO and observation locks on the publication path.
        let mut events = self.events.lock().map_err(|_| Error::NeedsRecovery)?;
        if events.len() >= 24_000 {
            return Err(Error::Limit("too many handoff batches"));
        }
        events.push(Event {
            previous,
            snapshot,
            locked_head,
            original_rows,
            original_bytes,
            refreshed,
            installed_rows,
            installed_bytes,
            prepare_ns,
            wait_ns: ns(waiting, locked),
            select_ns: ns(locked, installing),
            install_ns: ns(installing, installed),
            hold_ns: ns(locked, released),
        });
        Ok(true)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    schema: String,
    store: PathBuf,
    socket: PathBuf,
    store_id: StoreId,
    refresh: bool,
}

#[test]
#[ignore = "private server process started by qoredb-goals bench-handoff only"]
fn serve_trial() {
    let mut line = Vec::new();
    io::stdin()
        .lock()
        .take(4097)
        .read_to_end(&mut line)
        .unwrap();
    assert!(!line.is_empty() && line.len() <= 4096);
    let args: Start = serde_json::from_slice(&line).unwrap();
    assert_eq!(args.schema, "qoredb-goals/handoff-start/v1");
    let name = if args.refresh { "refresh" } else { "fast" };
    let root = args.store.parent().unwrap();
    assert_eq!(args.store, root.join(name));
    assert_eq!(args.store.canonicalize().unwrap(), args.store);
    assert_eq!(
        args.socket,
        root.join("sockets").join(format!("{name}.sock"))
    );
    let meta = root.symlink_metadata().unwrap();
    assert!(meta.is_dir() && meta.mode() & 0o7777 == 0o700);
    assert_eq!(meta.uid(), rustix::process::geteuid().as_raw());
    let read = |file: &str| -> Value {
        let path = root.join(file);
        let meta = path.symlink_metadata().unwrap();
        assert!(meta.is_file() && meta.len() <= 65536 && meta.nlink() == 1);
        serde_json::from_reader(File::open(path).unwrap().take(65536)).unwrap()
    };
    let plan = read("plan.json");
    assert_eq!(plan["schema"], "qoredb-goals/handoff-plan/v1");
    assert_eq!(plan["synthetic"], true);
    let seed = read("seed.json");
    assert_eq!(seed["audit"]["store_id"], json!(args.store_id));
    let file = args.store.join("store.qdb").symlink_metadata().unwrap();
    assert!(file.is_file() && file.nlink() == 1 && file.uid() == meta.uid());
    let mut receipt = File::create_new(root.join(format!("{name}-work.json"))).unwrap();
    let store = Store::open(&args.store, StoreOptions { cache_bytes: CACHE }).unwrap();
    let info = store.info().unwrap();
    assert_eq!(info.store_id, args.store_id);
    assert_eq!(
        (info.head, info.events, info.logical_payload_bytes),
        (4096, 8192, 204_800_000)
    );
    assert_eq!(store.text_progress().unwrap().unwrap().through, 16);
    let options = MaintenanceOptions {
        mode: MaintenanceMode::Auto,
        rows: ROWS,
        interval_ms: 1,
    };
    let mut server =
        Server::bind_managed(store, &args.socket, ServerOptions::default(), 8, options).unwrap();
    let probe = Arc::new(Probe {
        refresh: args.refresh,
        events: Mutex::new(Vec::new()),
    });
    server.attach_handoff_probe(probe.clone());
    let ready = json!({"v":1,"ready":true,"pid":std::process::id(),"socket":args.socket,
        "store_id":args.store_id,"refresh":args.refresh,"cache_bytes":CACHE,
        "max_clients":16,"group_size":8,"serial":false,"maintenance":options});
    println!("\nQOREDB_HANDOFF_READY {ready}");
    io::stdout().flush().unwrap();
    server.run().unwrap();
    let events = probe.events.lock().unwrap();
    serde_json::to_writer(
        &mut receipt,
        &json!({"schema":"qoredb-goals/handoff-work/v1",
        "store_id":args.store_id,"refresh":args.refresh,"events":*events}),
    )
    .unwrap();
    receipt.write_all(b"\n").unwrap();
    receipt.sync_all().unwrap();
}

#[test]
fn stop_prevents_a_prepared_refresh_from_advancing_coverage() {
    let (_dir, mut store) = super::tests::sample();
    store.index_text(Some(1)).unwrap();
    let db = Database::new(store, false, 8, MaintenanceOptions::default(), None, None).unwrap();
    let before = db.reader.text_progress().unwrap();
    let work = TextBatch::prepare(&db.reader, PageLimits::default())
        .unwrap()
        .unwrap();
    let probe = Probe {
        refresh: true,
        events: Mutex::new(Vec::new()),
    };
    db.stop();
    assert!(
        !probe
            .publish(&db, Batch::Text(work), Instant::now())
            .unwrap()
    );
    assert_eq!(db.reader.text_progress().unwrap(), before);
    assert!(probe.events.lock().unwrap().is_empty());
}
