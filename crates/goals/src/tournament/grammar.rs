use super::*;

pub type Code = [u8; 8];
pub const ARITY: Code = [3, 3, 2, 2, 5, 5, 5, 5];
pub const CONTROLS: [Code; 4] = [
    [0, 0, 0, 1, 0, 0, 0, 0],
    [1, 0, 0, 1, 0, 0, 0, 0],
    [2, 0, 0, 0, 1, 1, 3, 3],
    [0, 2, 0, 1, 3, 3, 4, 4],
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Seal {
    Outcomes,
    Inputs,
    Effects,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Source {
    Replica,
    Pull,
    Early,
    Symbol,
    LocalVerdicts,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Repair {
    Stop,
    Trust,
    Retry,
    Replay,
    Shadow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(super) struct Lane {
    pub source: Source,
    pub gap: Repair,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(super) struct Plan {
    pub seal: Seal,
    pub split: usize,
    pub fields: bool,
    pub fold: bool,
    pub lanes: [Lane; 2],
}

pub(super) fn canonical(mut code: Code) -> Result<Code> {
    ensure(
        code.iter().zip(ARITY).all(|(&v, max)| v < max),
        "instruction outside grammar",
    )?;
    if code[0] == 2 {
        code[3] = 0;
    }
    for i in 0..2 {
        if code[4 + i] == 0 {
            code[6 + i] = 0;
        }
    }
    if code[4..6] == [0, 0] && code[0] != 2 {
        code[1] = 0;
    }
    Ok(code)
}

impl Plan {
    pub fn parse(code: Code) -> Result<Self> {
        use Repair::*;
        use Seal::*;
        use Source::*;
        let c = canonical(code)?;
        Ok(Self {
            seal: [Outcomes, Inputs, Effects][usize::from(c[0])],
            split: usize::from(c[1]),
            fields: c[2] == 1,
            fold: c[3] == 1,
            lanes: std::array::from_fn(|i| Lane {
                source: [Replica, Pull, Early, Symbol, LocalVerdicts][usize::from(c[i + 4])],
                gap: [Stop, Trust, Retry, Replay, Shadow][usize::from(c[i + 6])],
            }),
        })
    }
}

#[test]
fn dead_instructions_are_not_inventions() {
    assert_eq!(canonical([1, 2, 0, 1, 0, 0, 4, 4]).unwrap(), CONTROLS[1]);
    assert_eq!(canonical([2, 0, 0, 1, 1, 1, 3, 3]).unwrap(), CONTROLS[2]);
    for (i, v) in ARITY.iter().enumerate() {
        let mut c = CONTROLS[0];
        c[i] = *v;
        assert!(Plan::parse(c).is_err());
    }
}
