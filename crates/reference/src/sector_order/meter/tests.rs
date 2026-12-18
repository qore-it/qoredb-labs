use super::*;
use std::os::unix::fs::{MetadataExt, symlink};
use tempfile::TempDir;

const IO: &str = "rchar: 999\nwchar: 2\nsyscr: 7\nsyscw: 1\nread_bytes: 1234\nwrite_bytes: 0\n";
const GEOM: (u64, u64, u64) = (512, 512, 512);

struct Fixture {
    _tmp: TempDir,
    root: PathBuf,
    sys: PathBuf,
    io: PathBuf,
}

impl Fixture {
    fn new(io: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let sys = root.join("sys");
        fs::create_dir_all(sys.join("dev/block")).unwrap();
        fs::create_dir_all(sys.join("devices")).unwrap();
        let io_path = root.join("io");
        fs::write(&io_path, io).unwrap();
        Self {
            _tmp: tmp,
            root,
            sys,
            io: io_path,
        }
    }

    fn devices(&self, rel: &str) -> PathBuf {
        self.sys.join("devices").join(rel)
    }

    fn link(&self, id: (u32, u32), rel: &str) {
        let link = self
            .sys
            .join("dev/block")
            .join(format!("{}:{}", id.0, id.1));
        if fs::symlink_metadata(&link).is_ok() {
            fs::remove_file(&link).unwrap();
        }
        symlink(self.devices(rel), link).unwrap();
    }

    fn geometry(&self, queue: &Path, geometry: (u64, u64, u64)) {
        fs::create_dir_all(queue).unwrap();
        fs::write(
            queue.join("logical_block_size"),
            format!("{}\n", geometry.0),
        )
        .unwrap();
        fs::write(
            queue.join("physical_block_size"),
            format!("{}\n", geometry.1),
        )
        .unwrap();
        fs::write(queue.join("minimum_io_size"), format!("{}\n", geometry.2)).unwrap();
    }

    fn add_disk(
        &self,
        rel: &str,
        id: (u32, u32),
        geometry: (u64, u64, u64),
        stat: &str,
    ) -> PathBuf {
        let dir = self.devices(rel);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("dev"), format!("{}:{}\n", id.0, id.1)).unwrap();
        fs::write(dir.join("stat"), format!("{stat}\n")).unwrap();
        self.geometry(&dir.join("queue"), geometry);
        self.link(id, rel);
        dir
    }

    fn add_partition(&self, rel: &str, id: (u32, u32), stat: &str) -> PathBuf {
        let dir = self.devices(rel);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("dev"), format!("{}:{}\n", id.0, id.1)).unwrap();
        fs::write(dir.join("stat"), format!("{stat}\n")).unwrap();
        fs::write(dir.join("partition"), "2\n").unwrap();
        self.link(id, rel);
        dir
    }

    fn slave(&self, from: &str, name: &str, to: &str) {
        let slaves = self.devices(from).join("slaves");
        fs::create_dir_all(&slaves).unwrap();
        symlink(self.devices(to), slaves.join(name)).unwrap();
    }

    fn experiment(&self) -> PathBuf {
        let dir = self.root.join("experiment");
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn write_io(&self, contents: &str) {
        fs::write(&self.io, contents).unwrap();
    }
}

fn dev(major: u32, minor: u32) -> u64 {
    rustix::fs::makedev(major, minor)
}

fn mapped_fixture() -> Fixture {
    let fx = Fixture::new(IO);
    fx.add_disk("pci/nvme0n1", (259, 0), (512, 4096, 1024), "0 0 0 0");
    fx.add_partition("pci/nvme0n1/nvme0n1p2", (259, 2), "20 1 2048 0");
    fx.add_disk("block/dm-0", (254, 0), (512, 8192, 2048), "10 1 1024 0");
    fx.slave("block/dm-0", "nvme0n1p2", "pci/nvme0n1/nvme0n1p2");
    fx
}

#[test]
fn parses_device_ids_stat_and_thread_io() {
    assert_eq!(parse_dev_id(" 259:2\n").unwrap(), (259, 2));
    assert!(parse_dev_id("259").is_err());
    assert!(parse_dev_id("259:2:3").is_err());
    assert!(parse_dev_id("+259:2").is_err());

    let stat = "17 2 34 4 5 6 7 8 9 10 11 12 13 14 15 16 17\n";
    assert_eq!(parse_stat(stat).unwrap(), (17, 34));
    assert_eq!(parse_stat("5 0 50").unwrap(), (5, 50));
    assert!(parse_stat("").is_err());
    assert!(parse_stat("1 2").is_err());
    assert!(parse_stat("1 x 3").is_err());
    assert!(parse_stat("1 2 3 -4").is_err());

    let io = "rchar: 99\nsyscr: 12\nread_bytes: 4096\nwrite_bytes: 7\n";
    assert_eq!(parse_thread_io(io).unwrap(), (4096, 12));
    assert_eq!(parse_thread_io(IO).unwrap(), (1234, 7));
    assert!(parse_thread_io("rchar: 1\nsyscr: 2\n").is_err());
    assert!(parse_thread_io("read_bytes: 1\n").is_err());
    assert!(parse_thread_io("read_bytes: 1\nread_bytes: 2\nsyscr: 3\n").is_err());
    assert!(parse_thread_io("read_bytes: 1\nsyscr: 1\nsyscr: 2\n").is_err());
    assert!(parse_thread_io("read_bytes: x\nsyscr: 3\n").is_err());
    assert!(parse_thread_io("read_bytes: 1\nsyscr: 3\ngarbage\n").is_err());
}

#[test]
fn discovers_chain_in_order_and_reports_absolute_counters() {
    let fx = mapped_fixture();
    let meter = Meter::for_device(dev(254, 0), &fx.sys, &fx.io).unwrap();
    let device = meter.device();
    assert_eq!(device.layers.len(), 2);
    let top = &device.layers[0];
    assert_eq!(
        (top.major, top.minor, top.logical, top.physical, top.minimum),
        (254, 0, 512, 8192, 2048)
    );
    let back = &device.layers[1];
    assert_eq!(
        (
            back.major,
            back.minor,
            back.logical,
            back.physical,
            back.minimum
        ),
        (259, 2, 512, 4096, 1024)
    );

    let first = meter.snapshot().unwrap();
    assert_eq!((first.task_bytes, first.task_syscr), (1234, 7));
    assert_eq!(first.layers.len(), 2);
    assert_eq!(
        (first.layers[0].requests, first.layers[0].sectors),
        (10, 1024)
    );
    assert_eq!(
        (first.layers[1].requests, first.layers[1].sectors),
        (20, 2048)
    );

    fs::write(fx.devices("block/dm-0").join("stat"), "11 2 1025 0\n").unwrap();
    fs::write(
        fx.devices("pci/nvme0n1/nvme0n1p2").join("stat"),
        "21 2 2049 0\n",
    )
    .unwrap();
    fx.write_io("syscr: 9\nread_bytes: 5000\n");
    let again = meter.snapshot().unwrap();
    assert_eq!((again.task_bytes, again.task_syscr), (5000, 9));
    assert_eq!(
        (again.layers[0].requests, again.layers[0].sectors),
        (11, 1025)
    );
    assert_eq!(
        (again.layers[1].requests, again.layers[1].sectors),
        (21, 2049)
    );
}

#[test]
fn discovers_partition_geometry_from_parent_queue() {
    let fx = Fixture::new(IO);
    fx.add_disk("pci/nvme0n1", (259, 0), (4096, 4096, 4096), "0 0 0 0");
    fx.add_partition("pci/nvme0n1/nvme0n1p2", (259, 2), "5 0 40 0");
    let meter = Meter::for_device(dev(259, 2), &fx.sys, &fx.io).unwrap();
    let device = meter.device();
    assert_eq!(device.layers.len(), 1);
    let layer = &device.layers[0];
    assert_eq!(
        (
            layer.major,
            layer.minor,
            layer.logical,
            layer.physical,
            layer.minimum
        ),
        (259, 2, 4096, 4096, 4096)
    );
    let snap = meter.snapshot().unwrap();
    assert_eq!((snap.layers[0].requests, snap.layers[0].sectors), (5, 40));
}

#[test]
fn discover_uses_experiment_directory_device() {
    let fx = Fixture::new(IO);
    let dir = fx.experiment();
    let meta = fs::metadata(&dir).unwrap();
    let id = (rustix::fs::major(meta.dev()), rustix::fs::minor(meta.dev()));
    fx.add_disk("block/top", id, GEOM, "7 0 70 0");
    let meter = Meter::discover_with(&dir, &fx.sys, &fx.io).unwrap();
    let device = meter.device();
    assert_eq!(device.layers.len(), 1);
    assert_eq!((device.layers[0].major, device.layers[0].minor), id);
    assert_eq!(meter.snapshot().unwrap().layers[0].sectors, 70);

    let file = fx.root.join("file");
    fs::write(&file, b"x").unwrap();
    assert!(Meter::discover_with(&file, &fx.sys, &fx.io).is_err());
}

#[test]
fn rejects_unsupported_fanout_and_loops() {
    let fx = mapped_fixture();
    fx.slave("block/dm-0", "extra", "pci/nvme0n1/nvme0n1p2");
    let err = Meter::for_device(dev(254, 0), &fx.sys, &fx.io)
        .err()
        .unwrap();
    assert!(err.contains("fanout"), "{err}");

    let fx = Fixture::new(IO);
    fx.add_disk("block/a", (254, 0), GEOM, "1 0 1 0");
    fx.add_disk("block/b", (254, 5), GEOM, "2 0 2 0");
    fx.slave("block/a", "b", "block/b");
    fx.slave("block/b", "a", "block/a");
    let err = Meter::for_device(dev(254, 0), &fx.sys, &fx.io)
        .err()
        .unwrap();
    assert!(err.contains("loop"), "{err}");
}

#[test]
fn rejects_alias_and_identity_mismatch() {
    let fx = Fixture::new(IO);
    fx.add_disk("block/top", (254, 0), GEOM, "1 0 1 0");
    fx.add_disk("block/backing", (259, 2), GEOM, "2 0 2 0");
    fx.add_disk("block/other", (259, 9), GEOM, "3 0 3 0");
    fs::write(fx.devices("block/other").join("dev"), "259:2\n").unwrap();
    fx.link((259, 2), "block/other");
    fx.slave("block/top", "backing", "block/backing");
    let err = Meter::for_device(dev(254, 0), &fx.sys, &fx.io)
        .err()
        .unwrap();
    assert!(err.contains("alias"), "{err}");

    let fx = Fixture::new(IO);
    fx.add_disk("block/top", (254, 0), GEOM, "1 0 1 0");
    fx.add_disk("block/backing", (259, 2), GEOM, "2 0 2 0");
    fx.slave("block/top", "backing", "block/backing");
    fs::write(fx.devices("block/top").join("dev"), "254:3\n").unwrap();
    let err = Meter::for_device(dev(254, 0), &fx.sys, &fx.io)
        .err()
        .unwrap();
    assert!(err.contains("identity"), "{err}");
}

#[test]
fn rejects_missing_or_invalid_counters() {
    let fx = mapped_fixture();
    let meter = Meter::for_device(dev(254, 0), &fx.sys, &fx.io).unwrap();
    let stat = fx.devices("block/dm-0").join("stat");
    fs::write(&stat, "1 2\n").unwrap();
    assert!(meter.snapshot().is_err());
    fs::remove_file(&stat).unwrap();
    assert!(meter.snapshot().is_err());
    fs::write(&stat, "1 0 1 0\n").unwrap();
    fx.write_io("rchar: 1\nsyscr: 2\n");
    assert!(meter.snapshot().is_err());
    fx.write_io(IO);
    fs::remove_file(&fx.io).unwrap();
    assert!(meter.snapshot().is_err());

    let fx = mapped_fixture();
    fs::remove_file(fx.devices("block/dm-0").join("stat")).unwrap();
    assert!(Meter::for_device(dev(254, 0), &fx.sys, &fx.io).is_err());

    let fx = mapped_fixture();
    fs::remove_file(fx.devices("block/dm-0").join("queue/logical_block_size")).unwrap();
    assert!(Meter::for_device(dev(254, 0), &fx.sys, &fx.io).is_err());

    let fx = Fixture::new(IO);
    fx.add_disk("block/top", (254, 0), GEOM, "1 0 1 0");
    fs::remove_dir_all(fx.devices("block/top").join("queue")).unwrap();
    assert!(Meter::for_device(dev(254, 0), &fx.sys, &fx.io).is_err());
}

#[test]
fn checks_identity_geometry_and_linkage_on_each_snapshot() {
    let fx = mapped_fixture();
    let meter = Meter::for_device(dev(254, 0), &fx.sys, &fx.io).unwrap();
    fs::write(
        fx.devices("block/dm-0").join("queue/logical_block_size"),
        "4096\n",
    )
    .unwrap();
    let err = meter.snapshot().err().unwrap();
    assert!(err.contains("geometry"), "{err}");

    let fx = mapped_fixture();
    let meter = Meter::for_device(dev(254, 0), &fx.sys, &fx.io).unwrap();
    fs::write(fx.devices("pci/nvme0n1/nvme0n1p2").join("dev"), "259:3\n").unwrap();
    let err = meter.snapshot().err().unwrap();
    assert!(err.contains("identity"), "{err}");

    let fx = mapped_fixture();
    let meter = Meter::for_device(dev(254, 0), &fx.sys, &fx.io).unwrap();
    fx.slave("block/dm-0", "extra", "pci/nvme0n1/nvme0n1p2");
    let err = meter.snapshot().err().unwrap();
    assert!(err.contains("fanout"), "{err}");

    let fx = mapped_fixture();
    let meter = Meter::for_device(dev(254, 0), &fx.sys, &fx.io).unwrap();
    fs::remove_file(fx.devices("block/dm-0").join("slaves/nvme0n1p2")).unwrap();
    let err = meter.snapshot().err().unwrap();
    assert!(err.contains("linkage"), "{err}");

    let fx = Fixture::new(IO);
    fx.add_disk("block/top", (254, 0), GEOM, "1 0 1 0");
    fx.add_disk("block/next", (259, 2), GEOM, "2 0 2 0");
    let meter = Meter::for_device(dev(254, 0), &fx.sys, &fx.io).unwrap();
    fx.slave("block/top", "next", "block/next");
    let err = meter.snapshot().err().unwrap();
    assert!(err.contains("backing"), "{err}");
}
