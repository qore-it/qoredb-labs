//! Two eight-position groups built at the same fully installed public cut.

use super::super::workload;
use qoredb::{
    handoff::branches::Select,
    quorum::{Leader, Network, Transaction},
};
use qoredb_reference::checked;

pub(super) fn groups<N: Network>(
    leader: &Leader<N>,
) -> Result<(Vec<Transaction>, Vec<Transaction>), String> {
    let mut first = Vec::with_capacity(8);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 100))?;
    checked(leader.point(&mut t, 3, Select::Latest))?;
    checked(t.put(10, 200, "w1-a"))?;
    first.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 101))?;
    checked(t.insert(11, 210, "w1-b"))?;
    first.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 102))?;
    checked(t.insert(4, 220, "dup-four"))?;
    first.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 103))?;
    checked(leader.point(&mut t, 5, Select::Latest))?;
    first.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 104))?;
    checked(leader.point(&mut t, 10, Select::Latest))?;
    first.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 105))?;
    checked(t.insert(11, 230, "dup-eleven"))?;
    first.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 106))?;
    checked(t.put(12, 220, "w1-c"))?;
    first.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 107))?;
    checked(leader.point(&mut t, 9, Select::Latest))?;
    first.push(t);

    let mut second = Vec::with_capacity(8);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 110))?;
    checked(leader.point(&mut t, 10, Select::Latest))?;
    second.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 111))?;
    checked(t.insert(10, 310, "dup-ten"))?;
    second.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 112))?;
    checked(leader.point(&mut t, 5, Select::Latest))?;
    second.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 113))?;
    checked(leader.point(&mut t, 11, Select::Latest))?;
    second.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 114))?;
    checked(t.insert(14, 320, "w2-e"))?;
    second.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 115))?;
    checked(t.insert(14, 330, "dup-fourteen"))?;
    second.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 116))?;
    checked(t.put(15, 330, "w2-g"))?;
    second.push(t);
    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 117))?;
    checked(leader.point(&mut t, 9, Select::Latest))?;
    second.push(t);
    Ok((first, second))
}
