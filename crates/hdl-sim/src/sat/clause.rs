//! Clause storage for the CDCL solver: the [`Clause`] record and the
//! `impl Solver` methods that add, learn, and reduce clauses. Split from
//! `sat.rs`.

use super::{lit_val, neg, Lit, Solver, NONE};

#[derive(Clone, Debug)]
pub(super) struct Clause {
    pub(super) lits: Vec<Lit>,
    pub(super) learned: bool,
}

impl Solver {
    /// Add a clause at level 0. Returns `false` if the CNF became UNSAT.
    pub fn add_clause(&mut self, lits: &[Lit]) -> bool {
        if !self.ok {
            return false;
        }
        let mut ls: Vec<Lit> = lits.to_vec();
        ls.sort_unstable();
        ls.dedup();
        // Tautology (contains l and ¬l) is always satisfied: drop it.
        let mut taut = false;
        for i in 0..ls.len().saturating_sub(1) {
            if ls[i] == neg(ls[i + 1]) {
                taut = true;
                break;
            }
        }
        if taut {
            return true;
        }
        // Drop literals already false at level 0; a true one satisfies the clause.
        let mut kept: Vec<Lit> = Vec::with_capacity(ls.len());
        for &l in &ls {
            match lit_val(&self.assigns, l) {
                1 => return true,
                -1 => {}
                _ => kept.push(l),
            }
        }
        match kept.len() {
            0 => {
                self.ok = false;
                false
            }
            1 => self.enqueue(kept[0], NONE),
            _ => {
                let ci = self.clauses.len();
                self.clauses.push(Clause {
                    lits: kept.clone(),
                    learned: false,
                });
                self.watches[kept[0] as usize].push(ci);
                self.watches[kept[1] as usize].push(ci);
                true
            }
        }
    }

    pub(super) fn add_learned(&mut self, lits: Vec<Lit>) -> usize {
        let ci = self.clauses.len();
        self.clauses.push(Clause {
            lits,
            learned: true,
        });
        self.watches[self.clauses[ci].lits[0] as usize].push(ci);
        self.watches[self.clauses[ci].lits[1] as usize].push(ci);
        ci
    }

    /// Drop the oldest half of non-locked learned clauses once there are many.
    pub(super) fn reduce_db(&mut self) {
        let learned: Vec<usize> = (0..self.clauses.len())
            .filter(|&i| self.clauses[i].learned)
            .collect();
        if learned.len() < 20_000 {
            return;
        }
        let cut = learned.len() / 2;
        let mut drop: Vec<bool> = vec![false; self.clauses.len()];
        for &ci in &learned[..cut] {
            let locked = self.reason.contains(&(ci as u32));
            if !locked {
                drop[ci] = true;
            }
        }
        let mut remap = vec![usize::MAX; self.clauses.len()];
        let mut kept: Vec<Clause> = Vec::new();
        for (ci, c) in self.clauses.iter().enumerate() {
            if drop[ci] {
                continue;
            }
            remap[ci] = kept.len();
            kept.push(c.clone());
        }
        // Fix reason pointers of assigned variables.
        for r in self.reason.iter_mut() {
            if *r != NONE {
                *r = remap[*r as usize] as u32;
            }
        }
        self.clauses = kept;
        self.watches = vec![Vec::new(); 2 * self.n_vars];
        for (ci, c) in self.clauses.iter().enumerate() {
            self.watches[c.lits[0] as usize].push(ci);
            if c.lits.len() > 1 {
                self.watches[c.lits[1] as usize].push(ci);
            }
        }
    }
}
