use super::*;

/// Each observation is an alternative surviving source, not another input to a joint decoder.
pub fn distinguish(target: &[u8], observations: &[Vec<u8>]) -> Result<Vec<u8>> {
    let n = target.len();
    ensure(
        (1..=8).contains(&n)
            && (1..=64).contains(&observations.len())
            && observations.iter().all(|row| row.len() == n),
        "invalid recovery observation table",
    )?;
    let mut edges = [0u8; 8];
    for i in 0..n {
        for j in 0..i {
            if target[i] != target[j] && observations.iter().any(|row| row[i] == row[j]) {
                edges[i] |= 1 << j;
            }
        }
    }
    Ok(minimum(&edges[..n]))
}

fn minimum(edges: &[u8]) -> Vec<u8> {
    fn paint(edges: &[u8], labels: &mut [u8], i: usize, used: u8, limit: u8) -> bool {
        if i == edges.len() {
            return true;
        }
        let mut banned = 0u8;
        for (j, label) in labels[..i].iter().enumerate() {
            if edges[i] & (1 << j) != 0 {
                banned |= 1 << label;
            }
        }
        for color in 0..limit.min(used + 1) {
            if banned & (1 << color) == 0 {
                labels[i] = color;
                if paint(edges, labels, i + 1, used.max(color + 1), limit) {
                    return true;
                }
            }
        }
        false
    }
    let mut labels = vec![0; edges.len()];
    for limit in 1..=edges.len() as u8 {
        if paint(edges, &mut labels, 0, 0, limit) {
            break;
        }
    }
    labels
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Loss {
    Paired,
    Independent,
    Blackout,
}

impl Loss {
    pub(super) const ALL: [Self; 3] = [Self::Paired, Self::Independent, Self::Blackout];
    pub(super) fn storage(self, survivors: u8) -> Vec<u8> {
        match self {
            Self::Paired => vec![survivors],
            Self::Independent => vec![3, 5, 6],
            Self::Blackout => vec![0],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Encoding {
    pub(super) layout: Layout,
    pub(super) ready: u8,
    pub vote: Layout,
    pub bits: [u8; 3],
}

pub(super) fn width(channel: Four) -> u8 {
    let max = channel.into_iter().max().unwrap_or_default();
    (u8::BITS - max.leading_zeros()) as u8
}

pub(super) fn alphabet(channel: Four) -> u8 {
    1 + channel.into_iter().max().unwrap_or_default()
}

fn normalized(channel: Four) -> bool {
    let mut next = 0;
    for x in channel {
        if x > next {
            return false;
        }
        next = next.max(x + 1);
    }
    true
}

pub(super) fn observations(layout: Layout, ready: u8, loss: Loss, voter: usize) -> Four {
    let mut edges = [0; 4];
    for survivors in [3, 5, 6] {
        if survivors & (1 << voter) == 0 {
            continue;
        }
        for stores in loss.storage(survivors) {
            let visible = ready & stores;
            for (i, row) in edges.iter_mut().enumerate() {
                for j in 0..i {
                    if layout
                        .iter()
                        .enumerate()
                        .all(|(k, site)| visible & (1 << k) == 0 || site[i] == site[j])
                    {
                        *row |= 1 << j;
                    }
                }
            }
        }
    }
    edges
}

pub(super) fn labels(edges: Four) -> Four {
    minimum(&edges).try_into().expect("four histories")
}

/// A durable coverage mask may influence the vote; the future lost site may not.
pub fn synthesize(layout: Layout, ready: u8, loss: Loss) -> Result<Encoding> {
    ensure(
        ready <= 7 && layout.into_iter().all(normalized),
        "bad coverage or noncanonical channel",
    )?;
    let vote = std::array::from_fn(|v| labels(observations(layout, ready, loss, v)));
    Ok(Encoding {
        layout,
        ready,
        vote,
        bits: vote.map(width),
    })
}

impl Encoding {
    /// Decode only the supplied evidence. No access to the original request or a guessed input.
    pub fn decode(&self, voter: usize, symbol: u8, fragments: [Option<u8>; 3]) -> Result<u8> {
        ensure(
            voter < 3
                && fragments
                    .iter()
                    .enumerate()
                    .all(|(i, x)| x.is_none() || self.ready & (1 << i) != 0),
            "unexpected recovery source",
        )?;
        let mut answer = None;
        for value in 0..4 {
            if self.vote[voter][value] == symbol
                && fragments
                    .iter()
                    .zip(self.layout)
                    .all(|(f, table)| f.is_none_or(|x| x == table[value]))
            {
                ensure(answer.is_none(), "indistinguishable caller choices")?;
                answer = Some(value as u8);
            }
        }
        answer.ok_or_else(|| GoalError::Invalid("inconsistent recovery evidence".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_pair_of_histories_collides_somewhere() {
        let channels = vec![vec![0, 0, 1], vec![0, 1, 1], vec![0, 1, 0]];
        assert_eq!(distinguish(&[0, 1, 2], &channels).unwrap(), [0, 1, 2]);
        for i in 0..3 {
            let mut partial = channels.clone();
            partial.remove(i);
            assert_eq!(
                distinguish(&[0, 1, 2], &partial).unwrap().iter().max(),
                Some(&1)
            );
        }
    }
}
