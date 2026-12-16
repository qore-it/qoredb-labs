//! Preserve the old store identity when reproducing a generated placement miss.
use super::*;
use std::io::Read;

#[derive(Serialize)]
pub(super) struct Seed {
    supplied: bool,
    sha256: Option<String>,
    #[serde(skip)]
    copy: Option<[Vec<u8>; 2]>,
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    ensure(
        meta.is_file() && meta.nlink() == 1 && (1..=limit).contains(&meta.len()),
        "expected a bounded regular seed file",
    )?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure(bytes.len() as u64 == meta.len(), "seed file changed length")?;
    Ok(bytes)
}

impl Seed {
    pub fn load(cli: &Cli) -> Result<Self> {
        let Some(root) = cli.flags.get("seed-package") else {
            return Ok(Self {
                supplied: false,
                sha256: None,
                copy: None,
            });
        };
        let root = Path::new(root);
        ensure(
            root.symlink_metadata()?.is_dir()
                && fs::read_dir(root)?
                    .take(3)
                    .collect::<std::io::Result<Vec<_>>>()?
                    .len()
                    == 2,
            "expected a generated two-file seed package",
        )?;
        let base = root.canonicalize()?;
        for dir in std::iter::once(required(cli, "work")?)
            .chain(cli.flags.get("tier-work").map(String::as_str))
        {
            let parent = Path::new(dir)
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            ensure(
                !parent.canonicalize()?.starts_with(&base),
                "work directories cannot reside inside the seed package",
            )?;
        }
        let manifest = read(&base.join("manifest.json"), 65536)?;
        let data = read(&base.join("store.qdb"), 8 * 1024 * 1024)?;
        Ok(Self {
            supplied: true,
            sha256: None,
            copy: Some([manifest, data]),
        })
    }

    pub fn prepare(
        &mut self,
        case: &Case<Partition>,
        history: &History,
    ) -> Result<(StoreId, Value)> {
        let (id, package) = if let Some([manifest, data]) = self.copy.take() {
            let dest = fresh_work(&case.dir.join("package"))?;
            fs::write(dest.join("manifest.json"), manifest)?;
            fs::write(dest.join("store.qdb"), &data)?;
            let package = case.cli("verify", &[&dest])?;
            ensure(
                package["sha256"] == qoredb_goals::canonical::sha256_hex(&data)
                    && package["store"]["head"] == WIDTH
                    && package["store"]["events"] == WIDTH
                    && package["store"]["recovery_mode"] == "scan",
                "expected a verified six-position benchmark seed",
            )?;
            let id = serde_json::from_value(package["store"]["store_id"].clone())?;
            let catalog = case.restore("check-seed", &package)?;
            let opts = ServiceOptions {
                max_clients: 2,
                serial: false,
                group_size: 1,
                maintenance: None,
                partition: None,
                tier: None,
                tier_read: None,
                tier_cache_bytes: None,
            };
            let mut server = Service::start(
                case.bin.path(),
                &catalog,
                &case.sockets.socket("check-seed")?,
                opts,
                &case.dir.join("check-seed.log"),
                case.deadline,
            )?;
            let mut c = Connection::connect(server.socket(), case.deadline)?;
            let seed = History {
                writes: history.writes[..WIDTH].to_vec(),
                keys: history.keys,
                shape: history.shape.clone(),
            };
            let status =
                crate::bench_server::placement::Status::parse(c.call(json!({"op":"partitions"}))?)?;
            ensure(
                status.through == 0 && status.head == WIDTH as u64,
                "seed history was already sealed",
            )?;
            seed.verify(&mut c, id)?;
            case.stop(&mut server, &mut c)?;
            (id, package)
        } else {
            case.seed_prefix(WIDTH, |i| history.writes[i].clone())?
        };
        self.sha256 = Some(
            package["sha256"]
                .as_str()
                .ok_or_else(|| GoalError::Invalid("missing seed digest".into()))?
                .to_owned(),
        );
        Ok((id, package))
    }
}
