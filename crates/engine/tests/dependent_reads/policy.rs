use super::protocol::{Launch, Plan, Receipt, Scope, Side};

#[derive(Clone, Copy, Default)]
pub struct Memory(Option<(Scope, bool)>);

impl Memory {
    pub fn observe(&mut self, scope: Scope, cue: Side, receipt: Receipt) {
        self.0 = Some((scope, receipt.selected != cue));
    }

    pub fn prior(self, scope: Scope) -> bool {
        self.0.is_some_and(|(old, flip)| {
            old.domain == scope.domain
                && old.branch == scope.branch
                && old.policy == scope.policy
                && old.cut <= scope.cut
                && flip
        })
    }
}

// No sequence number, pointer result, queue state or profile label.
#[derive(Clone, Copy)]
pub struct Signals {
    pub cue: Side,
    pub previous: bool,
    pub declared: Option<Side>,
    pub slots: usize,
}

impl Signals {
    pub fn cell(self) -> usize {
        2 * self.cue as usize + usize::from(self.previous)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Rule {
    Serial,
    Server,
    Batch,
    Left,
    Right,
    ClientCue,
    Cue,
    Persist,
    Toggle,
    Table([Launch; 4]),
}

pub const FIXED: [Rule; 9] = [
    Rule::Serial,
    Rule::Server,
    Rule::Batch,
    Rule::Left,
    Rule::Right,
    Rule::ClientCue,
    Rule::Cue,
    Rule::Persist,
    Rule::Toggle,
];

impl Rule {
    pub fn plan(self, s: Signals) -> Plan {
        let launch = if s.slots == 0 {
            Launch::Wait
        } else if let Some(known) = s.declared {
            Launch::One(known)
        } else {
            match self {
                Self::Batch if s.slots == 2 => Launch::Both,
                Self::Serial | Self::Server | Self::Batch => Launch::Wait,
                Self::Left => Launch::One(Side::Left),
                Self::Right => Launch::One(Side::Right),
                Self::ClientCue | Self::Cue => Launch::One(s.cue),
                Self::Persist => Launch::One(s.cue.flip(s.previous)),
                Self::Toggle => Launch::One(s.cue.flip(!s.previous)),
                Self::Table(entries) => entries[s.cell()],
            }
        };
        Plan {
            launch,
            forward: !matches!(self, Self::Serial | Self::ClientCue),
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::Table(cells) => cells
                .iter()
                .map(|action| match action {
                    Launch::Wait => '-',
                    Launch::One(Side::Left) => 'L',
                    Launch::One(Side::Right) => 'R',
                    Launch::Both => '*',
                })
                .collect(),
            _ => format!("{self:?}"),
        }
    }
}

pub fn actions(slots: usize) -> &'static [Launch] {
    const CHOICES: [Launch; 4] = [
        Launch::Wait,
        Launch::One(Side::Left),
        Launch::One(Side::Right),
        Launch::Both,
    ];
    &CHOICES[..match slots {
        0 => 1,
        1 => 3,
        2 => 4,
        _ => unreachable!(),
    }]
}

pub fn tables(slots: usize) -> impl Iterator<Item = Rule> {
    let choices = actions(slots);
    (0..choices.len().pow(4)).map(move |mut code| {
        Rule::Table(std::array::from_fn(|_| {
            let action = choices[code % choices.len()];
            code /= choices.len();
            action
        }))
    })
}
