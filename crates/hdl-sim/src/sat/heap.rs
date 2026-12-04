//! VSIDS activity heap for the CDCL solver: a binary max-heap over
//! variables with `impl Solver` methods. Split from `sat.rs`.

use super::{lit_of, Lit, Solver};
use hdl_syntax::expect_invariant;

impl Solver {
    pub(super) fn heap_less(&self, a: usize, b: usize) -> bool {
        self.activity[a] < self.activity[b]
    }

    pub(super) fn heap_sift_up(&mut self, mut i: usize) {
        while i > 0 {
            let parent = (i - 1) / 2;
            if self.heap_less(self.heap[parent], self.heap[i]) {
                self.heap.swap(parent, i);
                i = parent;
            } else {
                break;
            }
        }
    }

    pub(super) fn heap_sift_down(&mut self, mut i: usize) {
        loop {
            let l = 2 * i + 1;
            let r = l + 1;
            let mut best = i;
            if l < self.heap.len() && self.heap_less(self.heap[best], self.heap[l]) {
                best = l;
            }
            if r < self.heap.len() && self.heap_less(self.heap[best], self.heap[r]) {
                best = r;
            }
            if best == i {
                break;
            }
            self.heap.swap(i, best);
            i = best;
        }
    }

    pub(super) fn heap_insert(&mut self, v: usize) {
        if self.in_heap[v] {
            return;
        }
        self.in_heap[v] = true;
        self.heap.push(v);
        self.heap_sift_up(self.heap.len() - 1);
    }

    pub(super) fn heap_remove(&mut self, v: usize) {
        if !self.in_heap[v] {
            return;
        }
        let pos = expect_invariant!(
            self.heap.iter().position(|&x| x == v),
            "in_heap invariant: v is in the heap"
        );
        self.heap.swap_remove(pos);
        self.in_heap[v] = false;
        if pos < self.heap.len() {
            self.heap_sift_up(pos);
            self.heap_sift_down(pos);
        }
    }

    pub(super) fn heap_bump(&mut self, v: usize) {
        if let Some(pos) = self.heap.iter().position(|&x| x == v) {
            self.heap_sift_up(pos);
        }
    }

    pub(super) fn pick_branch(&mut self) -> Lit {
        while let Some(&v) = self.heap.last() {
            if self.assigns[v] != 0 {
                self.heap.pop();
                self.in_heap[v] = false;
                continue;
            }
            self.heap.pop();
            self.in_heap[v] = false;
            return lit_of(v, !self.phase[v]);
        }
        // Heap exhausted (should not happen when trail < n_vars): fall back.
        for v in 0..self.n_vars {
            if self.assigns[v] == 0 {
                return lit_of(v, !self.phase[v]);
            }
        }
        lit_of(0, false)
    }
}
