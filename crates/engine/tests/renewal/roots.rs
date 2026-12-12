use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Main(u8),
    Fork,
}

#[derive(Debug)]
struct Node {
    parent: Option<usize>,
    cut: Cut,
    incoming: usize,
}

// Branches and pins share logical roots. No physical generation lives here.
pub struct Roots {
    nodes: BTreeMap<usize, Node>,
    pins: BTreeMap<usize, usize>,
    after: Option<u8>,
    pub writes: usize,
}

impl Roots {
    pub fn new() -> Self {
        let anchor = Node {
            parent: None,
            cut: Cut::Main(2),
            incoming: 0,
        };
        Self {
            nodes: BTreeMap::from([(0, anchor)]),
            pins: BTreeMap::new(),
            after: None,
            writes: 1,
        }
    }

    pub fn branch(&mut self, child: usize, parent: usize) {
        let root = self.nodes.get_mut(&parent).unwrap();
        root.incoming += 1;
        let child_node = Node {
            parent: Some(parent),
            cut: Cut::Fork,
            incoming: 0,
        };
        assert!(self.nodes.insert(child, child_node).is_none());
        self.writes += 2;
    }

    pub fn pin(&mut self, handle: usize, node: usize) {
        self.nodes.get_mut(&node).unwrap().incoming += 1;
        assert!(self.pins.insert(handle, node).is_none());
        self.writes += 2;
    }

    pub fn cut(&self, handle: usize) -> Cut {
        self.nodes[&self.pins[&handle]].cut
    }

    pub fn subscribe(&mut self, after: u8) {
        assert!(self.after.replace(after).is_none());
        self.nodes.get_mut(&0).unwrap().incoming += 1;
        self.writes += 2;
    }

    pub fn cursor(&self) -> u8 {
        self.after.unwrap()
    }

    pub fn acknowledge(&mut self, position: u8) {
        assert_eq!(position, self.cursor() + 1);
        self.after = Some(position);
        self.writes += 1;
    }

    pub fn unsubscribe(&mut self) {
        self.after.take().unwrap();
        self.nodes.get_mut(&0).unwrap().incoming -= 1;
        self.writes += 2;
    }

    pub fn release(&mut self, handle: usize) {
        let node = self.pins.remove(&handle).unwrap();
        self.nodes.get_mut(&node).unwrap().incoming -= 1;
        self.writes += 2;
    }

    pub fn drop_branch(&mut self, node: usize) -> bool {
        if self.nodes[&node].incoming != 0 {
            return false;
        }
        let Some(parent) = self.nodes[&node].parent else {
            return false;
        };
        self.nodes.remove(&node);
        self.nodes.get_mut(&parent).unwrap().incoming -= 1;
        self.writes += 2;
        true
    }

    pub fn drained(&self) -> bool {
        self.nodes.len() == 1
            && self.pins.is_empty()
            && self.after.is_none()
            && self.nodes[&0].incoming == 0
    }
}
