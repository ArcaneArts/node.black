//! The lines beside a list of commits.

use super::Id;
use serde::{Deserialize, Serialize};

/// A line from one row of the list to the next. Lanes count from the left,
/// starting at zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Strand {
    /// The lane at the commit's own height.
    pub from: usize,
    /// The lane at the height of the next commit.
    pub to: usize,
}

/// The lanes between two rows. Each waits for one commit, further down.
#[derive(Debug, Clone, Default)]
pub(super) struct Lanes {
    waiting: Vec<Option<Id>>,
}

impl Lanes {
    /// From where an earlier page stopped.
    pub fn resume(waiting: &[Option<Id>]) -> Self {
        Self {
            waiting: waiting.to_vec(),
        }
    }

    pub fn waiting(&self) -> &[Option<Id>] {
        &self.waiting
    }

    /// Places the next commit. Gives its lane, and the lines that leave this
    /// row.
    pub fn place(&mut self, commit: Id, parents: &[Id]) -> (usize, Vec<Strand>) {
        let lane = match self.waiting.iter().position(|w| *w == Some(commit)) {
            Some(lane) => lane,
            None => self.free(),
        };
        // Lanes that waited for the same commit were already drawn into this
        // one, so nothing else can be waiting for it.
        self.waiting[lane] = None;

        let mut strands: Vec<_> = (0..self.waiting.len())
            .filter(|at| self.waiting[*at].is_some())
            .map(|at| Strand { from: at, to: at })
            .collect();
        for (nth, parent) in parents.iter().enumerate() {
            let to = match self.waiting.iter().position(|w| *w == Some(*parent)) {
                Some(there) => there,
                None => {
                    // The first parent goes straight on.
                    let to = if nth == 0 { lane } else { self.free() };
                    self.waiting[to] = Some(*parent);
                    to
                }
            };
            strands.push(Strand { from: lane, to });
        }
        while self.waiting.last() == Some(&None) {
            self.waiting.pop();
        }
        strands.sort_unstable();
        strands.dedup();
        (lane, strands)
    }

    fn free(&mut self) -> usize {
        let free = self.waiting.iter().position(Option::is_none);
        free.unwrap_or_else(|| {
            self.waiting.push(None);
            self.waiting.len() - 1
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Checks a drawing from the outside: following the lines from any commit leads
    /// to exactly its parents.
    fn follow(rows: &[(Id, usize, Vec<Strand>)]) -> HashMap<Id, Vec<Id>> {
        let mut leads = HashMap::new();
        for (at, (id, lane, strands)) in rows.iter().enumerate() {
            let mut found = Vec::new();
            for strand in strands.iter().filter(|s| s.from == *lane) {
                let mut on = strand.to;
                for (next, next_lane, next_strands) in &rows[at + 1..] {
                    if *next_lane == on {
                        found.push(*next);
                        break;
                    }
                    match next_strands.iter().find(|s| s.from == on) {
                        Some(strand) => on = strand.to,
                        None => break,
                    }
                }
            }
            leads.insert(*id, found);
        }
        leads
    }

    fn id(n: u8) -> Id {
        format!("{:040x}", u128::from(n) + 1).parse().unwrap()
    }

    /// Draws commits given as a number and the numbers of its parents.
    fn draw(commits: &[(u8, &[u8])]) -> Vec<(Id, usize, Vec<Strand>)> {
        let mut lanes = Lanes::default();
        let place = |(commit, parents): &(u8, &[u8])| {
            let parents: Vec<_> = parents.iter().map(|p| id(*p)).collect();
            let (lane, strands) = lanes.place(id(*commit), &parents);
            (id(*commit), lane, strands)
        };
        commits.iter().map(place).collect()
    }

    fn check(commits: &[(u8, &[u8])]) -> Vec<usize> {
        let rows = draw(commits);
        let leads = follow(&rows);
        for (commit, parents) in commits {
            let mut found = leads[&id(*commit)].clone();
            let mut parents: Vec<_> = parents.iter().map(|p| id(*p)).collect();
            found.sort();
            parents.sort();
            assert_eq!(found, parents, "the lines from {commit}");
        }
        rows.iter().map(|(_, lane, _)| *lane).collect()
    }

    #[test]
    fn a_straight_line_stays_in_one_lane() {
        assert_eq!(check(&[(3, &[2]), (2, &[1]), (1, &[])]), [0, 0, 0]);
    }

    #[test]
    fn a_branch_gets_its_own_lane_and_gives_it_back() {
        let lanes = check(&[(5, &[4, 3]), (4, &[2]), (3, &[2]), (2, &[1]), (1, &[])]);
        assert_eq!(lanes, [0, 0, 1, 0, 0]);
    }

    #[test]
    fn a_merge_of_many_and_two_beginnings() {
        check(&[
            (9, &[8, 7, 6, 5]),
            (8, &[4]),
            (7, &[4]),
            (6, &[5]),
            (5, &[]),
            (4, &[]),
        ]);
        check(&[(9, &[1]), (8, &[2]), (7, &[1, 2]), (2, &[]), (1, &[])]);
    }
}
