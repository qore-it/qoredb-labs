//! Simple-graph layouts, exact repair plans and GF(2) coefficients.

use std::collections::HashMap;

use crate::gf16::SITES;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Role {
    Vertex(usize),
    Parity,
    Empty,
}
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Symbol {
    Edge(usize),
    Parity,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Graph {
    pub vertices: usize,
    pub edges: Vec<(usize, usize)>,
    pub parity_site: usize,
}
impl Graph {
    pub fn new(vertices: usize, edges: Vec<(usize, usize)>) -> Self {
        assert!(vertices < SITES);
        for &(a, b) in &edges {
            assert!(a < vertices && b < vertices && a != b);
        }
        for (i, &(a, b)) in edges.iter().enumerate() {
            for &(c, d) in &edges[i + 1..] {
                assert_ne!((a.min(b), a.max(b)), (c.min(d), c.max(d)));
            }
        }
        Self {
            vertices,
            edges,
            parity_site: vertices,
        }
    }
    pub fn k(&self) -> usize {
        self.edges.len()
    }
    pub fn incident_edges(&self, vertex: usize) -> Vec<usize> {
        self.edges
            .iter()
            .enumerate()
            .filter_map(|(i, &(a, b))| (a == vertex || b == vertex).then_some(i))
            .collect()
    }
    pub fn degree(&self, vertex: usize) -> usize {
        self.incident_edges(vertex).len()
    }
    pub fn stored_symbols(&self, role: Role) -> Vec<Symbol> {
        match role {
            Role::Vertex(v) => self
                .incident_edges(v)
                .into_iter()
                .map(Symbol::Edge)
                .collect(),
            Role::Parity => vec![Symbol::Parity],
            Role::Empty => Vec::new(),
        }
    }
    pub fn edge_index(&self, a: usize, b: usize) -> Option<usize> {
        self.edges
            .iter()
            .position(|&(x, y)| (x == a && y == b) || (x == b && y == a))
    }
    pub fn degree_squares(&self) -> usize {
        (0..self.vertices).map(|v| self.degree(v).pow(2)).sum()
    }
    pub fn intersecting_edge_pairs(&self) -> usize {
        (0..self.vertices)
            .map(|v| self.degree(v) * self.degree(v).saturating_sub(1) / 2)
            .sum()
    }
    pub fn role_at(&self, pos: usize) -> Role {
        if pos < self.vertices {
            Role::Vertex(pos)
        } else if pos == self.parity_site {
            Role::Parity
        } else {
            Role::Empty
        }
    }
    pub fn available_endpoints(&self, edge: usize, lost: Role, second: Role) -> Vec<usize> {
        let (a, b) = self.edges[edge];
        let blocked = |v: usize| {
            matches!(lost, Role::Vertex(x) if x == v) || matches!(second, Role::Vertex(x) if x == v)
        };
        [a, b].into_iter().filter(|&v| !blocked(v)).collect()
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadCopy {
    pub symbol: Symbol,
    pub helper_pos: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub reads: usize,
    pub writes: usize,
    pub max_load: usize,
    pub targets: Vec<Symbol>,
    pub read_copies: Vec<ReadCopy>,
}
pub fn symbol_mask(symbol: Symbol, k: usize) -> u16 {
    match symbol {
        Symbol::Edge(i) => {
            assert!(i < k);
            1u16 << i
        }
        Symbol::Parity => ((1u32 << k) - 1) as u16,
    }
}
pub fn solve_coefficients(vectors: &[u16], target: u16) -> Option<u64> {
    let (mut basis, mut coeffs) = ([0u16; 16], [0u64; 16]);
    for (i, &vector) in vectors.iter().enumerate() {
        let (mut value, mut coeff) = (vector, 1u64 << i);
        while value != 0 {
            let bit = value.ilog2() as usize;
            if basis[bit] == 0 {
                basis[bit] = value;
                coeffs[bit] = coeff;
                break;
            }
            value ^= basis[bit];
            coeff ^= coeffs[bit];
        }
    }
    let (mut value, mut coeff) = (target, 0u64);
    while value != 0 {
        let bit = value.ilog2() as usize;
        if basis[bit] == 0 {
            return None;
        }
        value ^= basis[bit];
        coeff ^= coeffs[bit];
    }
    Some(coeff)
}
struct Assign<'a> {
    items: &'a [Vec<usize>],
    loads: [usize; SITES],
    best: usize,
    best_choices: Vec<usize>,
    choices: Vec<usize>,
}
impl Assign<'_> {
    fn walk(&mut self, index: usize, current: usize) {
        if current >= self.best {
            return;
        }
        if index == self.items.len() {
            self.best = current;
            self.best_choices = self.choices.clone();
            return;
        }
        for &site in &self.items[index] {
            let old = self.loads[site];
            self.loads[site] = old + 1;
            self.choices.push(site);
            self.walk(index + 1, current.max(old + 1));
            self.choices.pop();
            self.loads[site] = old;
        }
    }
}
pub fn min_max_assignment(items: &[Vec<usize>]) -> Option<(usize, Vec<usize>)> {
    if items.is_empty() {
        return Some((0, Vec::new()));
    }
    if items.iter().any(Vec::is_empty) {
        return None;
    }
    let mut state = Assign {
        items,
        loads: [0usize; SITES],
        best: usize::MAX,
        best_choices: Vec::new(),
        choices: Vec::new(),
    };
    state.walk(0, 0);
    Some((state.best, state.best_choices))
}
pub fn repair_plan(graph: &Graph, lost: Role, second: Role) -> Option<Plan> {
    let targets = graph.stored_symbols(lost);
    if matches!(lost, Role::Empty) {
        return Some(Plan {
            reads: 0,
            writes: 0,
            max_load: 0,
            targets,
            read_copies: Vec::new(),
        });
    }
    let k = graph.k();
    let symbols: Vec<Symbol> = match lost {
        Role::Parity => (0..k).map(Symbol::Edge).collect(),
        Role::Vertex(v) => match second {
            Role::Vertex(u) if graph.edge_index(v, u).is_some() => {
                let missing = graph.edge_index(v, u).expect("edge");
                let mut list = vec![Symbol::Parity];
                list.extend((0..k).filter(|&e| e != missing).map(Symbol::Edge));
                list
            }
            _ => targets.clone(),
        },
        Role::Empty => unreachable!(),
    };
    let candidates: Vec<Vec<usize>> = symbols
        .iter()
        .map(|&symbol| match symbol {
            Symbol::Edge(e) => graph.available_endpoints(e, lost, second),
            Symbol::Parity if !matches!(lost, Role::Parity) && !matches!(second, Role::Parity) => {
                vec![graph.parity_site]
            }
            Symbol::Parity => Vec::new(),
        })
        .collect();
    let (max_load, helpers) = min_max_assignment(&candidates)?;
    let read_copies = symbols
        .into_iter()
        .zip(helpers)
        .map(|(symbol, helper_pos)| ReadCopy { symbol, helper_pos })
        .collect::<Vec<_>>();
    Some(Plan {
        reads: read_copies.len(),
        writes: targets.len(),
        max_load,
        targets,
        read_copies,
    })
}
pub fn plan_cache(graph: &Graph) -> HashMap<(Role, Role), Plan> {
    let mut cache = HashMap::new();
    for lost_pos in 0..SITES {
        for second_pos in 0..SITES {
            if lost_pos == second_pos {
                continue;
            }
            let key = (graph.role_at(lost_pos), graph.role_at(second_pos));
            cache
                .entry(key)
                .or_insert_with(|| repair_plan(graph, key.0, key.1).expect("contract repair"));
        }
    }
    cache
}
pub fn verify_plan(graph: &Graph, lost: Role, second: Role, plan: &Plan) -> (usize, usize) {
    assert_eq!(
        (plan.reads, plan.writes),
        (plan.read_copies.len(), plan.targets.len())
    );
    let mut loads = [0usize; SITES];
    for copy in &plan.read_copies {
        let helper = graph.role_at(copy.helper_pos);
        assert!(!matches!(helper, Role::Empty));
        assert!(helper != lost && helper != second);
        if let Symbol::Edge(e) = copy.symbol {
            let (a, b) = graph.edges[e];
            assert!(copy.helper_pos == a || copy.helper_pos == b);
        } else {
            assert_eq!(copy.helper_pos, graph.parity_site);
        }
        loads[copy.helper_pos] += 1;
    }
    assert_eq!(plan.max_load, loads.iter().copied().max().unwrap_or(0));
    let k = graph.k();
    let vectors: Vec<u16> = plan
        .read_copies
        .iter()
        .map(|c| symbol_mask(c.symbol, k))
        .collect();
    for &target in &plan.targets {
        let target_mask = symbol_mask(target, k);
        let coeff = solve_coefficients(&vectors, target_mask).expect("span target");
        let combined = vectors.iter().enumerate().fold(0u16, |acc, (i, &v)| {
            if coeff & (1u64 << i) != 0 {
                acc ^ v
            } else {
                acc
            }
        });
        assert_eq!(combined, target_mask);
    }
    (plan.targets.len(), plan.targets.len())
}
