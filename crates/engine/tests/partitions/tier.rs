use crate::support::*;
use qoredb::backup::{BackupOptions, backup_bound, restore};
use qoredb::service::{TierOptions, TierStatus};

fn serve(root: &Path, socket: &Path, tier: &Path, hot_rows: u64) -> Running {
    let db = Store::open_bound(root, StoreOptions::default(), Some(tier)).unwrap();
    let server = Server::bind_with_tier(
        db,
        socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions {
            mode: MaintenanceMode::Eager,
            rows: 2,
            interval_ms: 1,
        },
        Some(PartitionOptions {
            rows: 4,
            hot_rows,
            interval_ms: 1,
        }),
        TierOptions {
            paused: false,
            interval_ms: 1,
        },
    )
    .unwrap();
    Running::spawn(server, socket)
}

fn drained(c: &mut Client, through: u64) -> TierStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier().unwrap();
        if !state.pending && state.info.through == through {
            return state;
        }
        assert!(Instant::now() < deadline, "tier did not advance: {state:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn main_branch_guard_and_subscription_follow_the_move_and_portable_restore() {
    let dir = temp();
    let root = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    seed(&root, 4);
    let mut server = serve(&root, &socket, &objects, 4);
    let mut c = server.client();
    let early = c.pin("main", None).unwrap();
    c.fork("draft", &early).unwrap();
    let draft = c.pin("draft", None).unwrap();
    let mut tx = c.begin_transaction("planned").unwrap();
    let observed = tx.point(&entity(3), Selector::Latest).unwrap().unwrap();
    tx.write(put(&entity(3), "replaced", 100)).unwrap();
    let plan = tx.prepare().unwrap();
    c.subscribe("feed", 0).unwrap();
    let outstanding = c.poll("feed", PageLimits::default(), 0).unwrap();
    assert_eq!(outstanding.through, 4);
    assert_eq!(c.tier().unwrap().moves, 0);
    for i in 4..8 {
        commit(&mut c, i);
    }
    wait_maintenance(&mut c, WAIT, |s| s.text.is_some_and(|p| p.complete));
    let t = drained(&mut c, 4);
    assert_eq!(
        (t.info.partitions, t.moves, t.info.sealed_through),
        (1, 1, 4)
    );
    assert_eq!(t.info.file_bytes, t.written_bytes);
    assert_eq!(t.info.locator_bytes, 76);
    assert_eq!(t.info.directory_bytes, 96);
    assert_eq!(t.reused_bytes, 0);
    let page = c.feed(&early, 0, PageLimits::default()).unwrap();
    assert_eq!(page.items.len(), 4);
    let fetched = c.tier().unwrap();
    assert_eq!(fetched.object_reads - t.object_reads, 1);
    assert_eq!(
        fetched.object_read_bytes - t.object_read_bytes,
        t.info.file_bytes
    );
    assert_eq!(
        c.poll("feed", PageLimits::default(), 0).unwrap(),
        outstanding
    );
    let decision = plan.commit(&mut c).unwrap();
    assert_eq!(decision.sequence, Some(9));
    assert_eq!(
        c.point(&draft, &entity(3), Selector::Latest)
            .unwrap()
            .unwrap()
            .version,
        observed
    );
    let branch_request = TransactionRequest {
        request_id: "draft-1".into(),
        conditions: vec![Condition::Version {
            entity: entity(3),
            version: observed.id,
        }],
        mutations: vec![put(&entity(3), "private edit", 3)],
    };
    let changed = c.branch_transact(&draft, &branch_request).unwrap();
    assert_eq!(changed.outcome.sequence, Some(5));
    wait_maintenance(&mut c, WAIT, |s| s.text.is_some_and(|p| p.complete));
    assert_same_answer(&mut c, &early, "target", SearchSelector::All, 4);
    assert_eq!(c.commit(&request("w0", mutation(0))).unwrap().sequence, 1);
    server.stop();
    let package = dir.path().join("saved");
    let copy = dir.path().join("copy");
    let saved = backup_bound(&root, &package, BackupOptions::default(), Some(&objects)).unwrap();
    fs::rename(&objects, dir.path().join("unavailable")).unwrap();
    assert_eq!(
        restore(&package, &copy, BackupOptions::default()).unwrap(),
        saved
    );
    let mut portable = Running::legacy(&socket, &copy, Legacy::Bind);
    let mut r = portable.client();
    assert_eq!(r.tier().unwrap().info.through, 0);
    assert_eq!(r.partitions().unwrap().info.through, 4);
    assert_eq!(plan.commit(&mut r).unwrap(), decision);
    assert_eq!(r.branch_transact(&draft, &branch_request).unwrap(), changed);
    let head = r.pin("draft", None).unwrap();
    let branch = r
        .point(&head, &entity(3), Selector::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(branch.predecessor_origin.as_deref(), Some("main"));
    assert_eq!(branch.version.operation.payload(), Some("private edit"));
    assert_eq!(
        r.poll("feed", PageLimits::default(), 0).unwrap(),
        outstanding
    );
    assert_eq!(
        r.ack("feed", outstanding.token.as_ref().unwrap())
            .unwrap()
            .acknowledged,
        4
    );
    assert_latest(&mut r, &early, 4);
    portable.stop();
}

#[test]
fn an_interior_loss_aborts_packaging_and_poisons_the_reader() {
    let dir = temp();
    let root = dir.path().join("db");
    let objects = dir.path().join("objects");
    fs::create_dir(&objects).unwrap();
    let socket = dir.path().join("db.sock");
    seed(&root, 16);
    let mut server = serve(&root, &socket, &objects, 0);
    let mut client = server.client();
    let state = drained(&mut client, 16);
    assert_eq!(state.moves, 4);
    let cut = client.pin("main", None).unwrap();
    assert_latest(&mut client, &cut, 16);
    server.stop();
    let target = fs::read_dir(&objects)
        .unwrap()
        .map(|p| p.unwrap().path())
        .find(|path| {
            let data = fs::read(path).unwrap();
            data.windows(payload(6).len())
                .any(|w| w == payload(6).as_bytes())
        })
        .unwrap();
    let hidden = dir.path().join("not-routed");
    fs::rename(&target, &hidden).unwrap();
    let dest = dir.path().join("package");
    assert!(backup_bound(&root, &dest, BackupOptions::default(), Some(&objects)).is_err());
    assert!(!dest.exists());
    let mut db = Store::open_bound(&root, StoreOptions::default(), Some(&objects)).unwrap();
    let pin = db.pin(None).unwrap();
    assert!(db.audit_page(pin, 0, PageLimits::default()).is_err());
    assert!(matches!(
        db.commit(&request("blocked", mutation(16))),
        Err(qoredb::Error::NeedsRecovery)
    ));
    drop(db);
    fs::rename(&hidden, &target).unwrap();
    let db = Store::open_bound(&root, StoreOptions::default(), Some(&objects)).unwrap();
    assert_eq!(
        db.audit_page(pin, 0, PageLimits::default())
            .unwrap()
            .transactions,
        16
    );
    assert_eq!(db.info().unwrap().head, 16);
}
