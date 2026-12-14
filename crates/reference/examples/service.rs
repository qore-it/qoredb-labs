//! One authority, two private histories and a subscriber.
use qoredb::{
    RuleCompression,
    handoff::branches::{Action, Edit, Request, Select, Write},
    quorum::{Command, Mode, Verdict},
};
use qoredb_reference::{
    Result, catalog::Catalog, checked, local::Local, stream::Subscription, view,
};

fn main() -> Result<()> {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut domain = Local::create(&root.path().join("voters"), [10, 20, 30])?;
    let leader = domain.service_mut();
    let mut tx = checked(leader.begin(0, 0, 1))?;
    checked(tx.insert(0, 100, "red orchard"))?;
    checked(tx.insert(17, 120, "blue lake"))?;
    let batch = checked(leader.certify(Mode::Ordered, &[tx]))?;
    if batch.outcomes[0].verdict != Verdict::Committed {
        return Err("creation failed".into());
    }
    let parent = view(leader, 0, 0, None)?;
    checked(leader.commit(&Command {
        actor: 0,
        request: Request {
            id: 2,
            base: parent.clone(),
            action: Action::Fork { child: 1, owner: 7 },
        },
    }))?;
    let branch = view(leader, 7, 1, None)?;
    checked(leader.commit(&Command {
        actor: 7,
        request: Request {
            id: 3,
            base: branch,
            action: Action::Update(vec![Write {
                key: 0,
                time: 20,
                edit: Edit::Put("private correction".into()),
            }]),
        },
    }))?;
    let current = view(leader, 7, 1, None)?;
    let index = Catalog::create(&root.path().join("branch"), leader, 7, 1, &RuleCompression)?;
    let at = index.point(leader, 7, &current, 0, Select::Effective(25))?;
    println!("Effective at 25: {:?}", at.document);
    let mut subscriber = Subscription::new(7, current);
    while !subscriber.drained() {
        subscriber.consume(leader, 7, 2, |batch| {
            for tx in batch {
                println!("position {}: {} changes", tx.position, tx.changes.len());
            }
            Ok(())
        })?;
    }
    Ok(())
}
