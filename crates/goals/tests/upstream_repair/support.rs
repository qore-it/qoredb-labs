use crate::code::{self, Layout};
use crate::data::{Data, Manifest};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::convergence::upstream::relay::{
    HELPERS, NODES, OperatorMatrix, PACKETS_PER_HELPER, Partial, PartialReceiver,
    RepairAuthorization, RepairVersion, Route, SourcePackets, TrustedManifest, TrustedPlan,
    build_partial,
};

pub const TOPOLOGY_PLAN: &[u8] = include_bytes!("../../../../docs/research/topology-plan.json");
pub const TOPOLOGY_PLAN_SHA256: &str =
    "bac07cfb0467c7f596844c71431c8626a528a79c75f8ed8e26ab84d22c7a943b";

pub struct Fixture {
    pub lost: usize,
    pub helpers: [usize; HELPERS],
    pub rows: [usize; PACKETS_PER_HELPER],
    pub d019: code::Operator,
    pub operator: OperatorMatrix,
    pub plan: TrustedPlan,
    pub auth: RepairAuthorization,
    pub source: SourcePackets,
}

pub fn anchored_manifest(data: &Data) -> (TrustedManifest, Vec<u8>) {
    let bytes = Manifest::of(Layout::Array8, data).bytes();
    let anchor = sha256_hex(&bytes);
    (
        TrustedManifest::from_anchored_bytes(&bytes, &anchor).unwrap(),
        bytes,
    )
}

pub fn fixture(
    data: &Data,
    manifest: &TrustedManifest,
    lost: usize,
    withheld: usize,
    version: RepairVersion,
) -> Fixture {
    let equations = code::equations(true);
    let scheme = code::Scheme::build(Layout::Array8, lost, withheld);
    for rows in &scheme.rows {
        assert_eq!(rows, &scheme.rows[0]);
    }
    let helpers: [usize; HELPERS] = scheme.helpers.clone().try_into().expect("six helpers");
    let rows: [usize; PACKETS_PER_HELPER] = scheme.rows[0].clone().try_into().expect("eight rows");
    let reads = scheme.reads();
    let d019 = code::operator(&equations, &code::coords(&[lost]), &reads).unwrap();
    assert_eq!(d019.targets.len(), 16);
    let operator = OperatorMatrix::new(d019.coefs.clone()).unwrap();
    let plan = TrustedPlan::from_anchored_plan(
        TOPOLOGY_PLAN,
        TOPOLOGY_PLAN_SHA256,
        manifest.clone(),
        &operator,
    )
    .unwrap();
    let mut packets = Vec::with_capacity(HELPERS);
    for &helper in &helpers {
        let mut set = Vec::with_capacity(PACKETS_PER_HELPER);
        for &row in &rows {
            set.push(data.nodes[helper][row].clone());
        }
        packets.push(set);
    }
    let source = SourcePackets::new(&helpers, &rows, packets).unwrap();
    let auth = RepairAuthorization::new(
        &plan,
        lost,
        &format!("Array8/node-{lost}"),
        "D019/canonical",
        "D019-canonical-data",
        &helpers,
        version,
    )
    .unwrap();
    Fixture {
        lost,
        helpers,
        rows,
        d019,
        operator,
        plan,
        auth,
        source,
    }
}

pub fn direct_rows(f: &Fixture, data: &Data) -> Vec<Vec<u8>> {
    let reads: Vec<Vec<u8>> = f
        .helpers
        .iter()
        .flat_map(|&helper| {
            f.rows
                .iter()
                .map(move |&row| data.nodes[helper][row].clone())
        })
        .collect();
    f.d019.apply(&reads)
}

pub fn route_order(helpers: &[usize; HELPERS], rotation: usize) -> [usize; HELPERS] {
    let mut order = [0usize; HELPERS];
    for (position, slot) in order.iter_mut().enumerate() {
        *slot = helpers[(position + rotation) % HELPERS];
    }
    order
}

pub fn expected_tx_rx(
    route: Route,
    rotation: usize,
    helpers: &[usize; HELPERS],
    target: usize,
) -> ([usize; NODES], [usize; NODES]) {
    let order = route_order(helpers, rotation);
    let mut tx = [0usize; NODES];
    let mut rx = [0usize; NODES];
    match route {
        Route::Direct => {
            for &helper in helpers {
                tx[helper] = PACKETS_PER_HELPER;
            }
            rx[target] = 48;
        }
        Route::OneCombiner => {
            let leader = order[0];
            for &sender in &order[1..] {
                tx[sender] = PACKETS_PER_HELPER;
                rx[leader] += PACKETS_PER_HELPER;
            }
            tx[leader] += 16;
            rx[target] = 16;
        }
        Route::SplitTwo => {
            for (position, &helper) in order.iter().enumerate() {
                if position == 0 || position == 3 {
                    tx[helper] = 16;
                } else {
                    tx[helper] = PACKETS_PER_HELPER;
                    let leader = if position < 3 { order[0] } else { order[3] };
                    rx[leader] += PACKETS_PER_HELPER;
                }
            }
            rx[target] = 32;
        }
    }
    (tx, rx)
}

pub fn subset_ops(
    operator: &code::Operator,
    helpers: &[usize; HELPERS],
    subset: &[usize],
) -> usize {
    let mut total = 0usize;
    for line in &operator.coefs {
        for &helper in subset {
            let slot = helpers
                .iter()
                .position(|&candidate| candidate == helper)
                .expect("helper slot");
            let start = slot * PACKETS_PER_HELPER;
            total += line[start..start + PACKETS_PER_HELPER]
                .iter()
                .filter(|&&value| value != 0)
                .count();
        }
    }
    total
}

pub fn control_setup() -> (Fixture, TrustedManifest, Vec<u8>, Vec<Vec<u8>>) {
    let data = crate::data::canonical(Layout::Array8);
    let (manifest, manifest_bytes) = anchored_manifest(&data);
    let fixture = fixture(&data, &manifest, 0, 1, RepairVersion::new(7, 1, 42));
    let original = data.nodes[fixture.lost].clone();
    (fixture, manifest, manifest_bytes, original)
}

pub fn one_partial(f: &Fixture) -> Partial {
    build_partial(
        &f.plan,
        &f.auth,
        &f.source,
        &f.operator,
        Route::OneCombiner,
        0,
        0,
    )
    .unwrap()
}

pub fn one_receiver(f: &Fixture) -> PartialReceiver {
    PartialReceiver::new(&f.plan, f.auth.clone(), Route::OneCombiner, 0).unwrap()
}
