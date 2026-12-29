//! Phase 5.2 prototype: 4-state `Sv { val, x_mask }` representation.
//!
//! Measures the code-size and performance delta of the 4-state
//! representation vs the current 2-state `u64` AOT, on a minimal
//! design (signal declaration, assignment, AND operation, display).
//!
//! This is a standalone prototype — it does NOT integrate with the
//! existing AOT codegen. The goal is to validate the representation
//! and measure the delta before committing to full integration (5.3).

use std::time::Instant;

/// 4-state value: `val` holds the 2-state bits, `x_mask` has 1-bits
/// where the value is X. X positions in `val` are conventionally 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sv {
    val: u64,
    x_mask: u64,
}

impl Sv {
    const fn known(v: u64) -> Self {
        Self { val: v, x_mask: 0 }
    }

    #[allow(dead_code)]
    const fn x() -> Self {
        Self {
            val: 0,
            x_mask: u64::MAX,
        }
    }

    /// 4-state AND: X propagates unless the other operand is known 0.
    ///
    /// Truth table per bit:
    ///   0 & * = 0    (known 0 dominates)
    ///   1 & 1 = 1
    ///   1 & X = X
    ///   X & X = X
    ///
    /// x_result = (x_a | x_b) & (val_a | x_a) & (val_b | x_b)
    ///   — X in result only when at least one input is X AND neither
    ///     input is known 0.
    /// val_result = val_a & val_b & !x_result
    ///   — known-1 only when both inputs are known 1.
    fn and(self, rhs: Self) -> Self {
        let x_result =
            (self.x_mask | rhs.x_mask) & (self.val | self.x_mask) & (rhs.val | rhs.x_mask);
        let val_result = self.val & rhs.val & !x_result;
        Self {
            val: val_result,
            x_mask: x_result,
        }
    }

    /// 4-state OR: X propagates unless the other operand is known 1.
    fn or(self, rhs: Self) -> Self {
        let x_result =
            (self.x_mask | rhs.x_mask) & !(self.val & !self.x_mask) & !(rhs.val & !rhs.x_mask);
        let val_result = (self.val | rhs.val) & !x_result;
        Self {
            val: val_result,
            x_mask: x_result,
        }
    }

    /// 4-state NOT: X stays X, known bits flip.
    fn not(self) -> Self {
        Self {
            val: !self.val & !self.x_mask,
            x_mask: self.x_mask,
        }
    }

    /// Render as a hex string, with 'x' for X nibbles (matching the
    /// interpreter's display format).
    #[allow(dead_code)]
    fn to_hex(self, width: usize) -> String {
        let nibbles = width.div_ceil(4);
        let mut s = String::new();
        for i in (0..nibbles).rev() {
            let shift = i * 4;
            let x_nibble = (self.x_mask >> shift) & 0xF;
            if x_nibble != 0 {
                // Partial X nibble: show 'x' if any bit is X.
                s.push('x');
            } else {
                let v = (self.val >> shift) & 0xF;
                s.push(char::from_digit(v as u32, 16).unwrap());
            }
        }
        s
    }
}

/// 2-state baseline for comparison.
#[derive(Clone, Copy, Debug)]
struct V2 {
    val: u64,
}

impl V2 {
    fn and(self, rhs: Self) -> Self {
        Self {
            val: self.val & rhs.val,
        }
    }
}

#[test]
fn sv_and_truth_table() {
    // Use single-bit values (bit 0 only) for clean truth-table checks.
    let zero = Sv::known(0);
    let one = Sv::known(1);
    let x_bit0 = Sv { val: 0, x_mask: 1 };

    // 0 & 0 = 0
    assert_eq!(zero.and(zero), Sv::known(0));
    // 0 & 1 = 0
    assert_eq!(zero.and(one), Sv::known(0));
    // 0 & X = 0 (known 0 dominates)
    let r = zero.and(x_bit0);
    assert_eq!(r.x_mask & 1, 0);
    assert_eq!(r.val & 1, 0);
    // 1 & 0 = 0
    assert_eq!(one.and(zero), Sv::known(0));
    // 1 & 1 = 1
    assert_eq!(one.and(one), Sv::known(1));
    // 1 & X = X
    let r = one.and(x_bit0);
    assert_eq!(r.x_mask & 1, 1);
    // X & 0 = 0 (known 0 dominates)
    let r = x_bit0.and(zero);
    assert_eq!(r.x_mask & 1, 0);
    assert_eq!(r.val & 1, 0);
    // X & 1 = X
    let r = x_bit0.and(one);
    assert_eq!(r.x_mask & 1, 1);
    // X & X = X
    let r = x_bit0.and(x_bit0);
    assert_eq!(r.x_mask & 1, 1);
}

#[test]
fn sv_or_truth_table() {
    // Use single-bit values (bit 0 only) for clean truth-table checks.
    let zero = Sv::known(0); // bit0=0, rest=0 (all known)
    let one = Sv::known(1); // bit0=1, rest=0 (all known)
    let x_bit0 = Sv { val: 0, x_mask: 1 }; // bit0=X, rest=0 (known)

    // 0 | 0 = 0
    assert_eq!(zero.or(zero), Sv::known(0));
    // 0 | 1 = 1
    assert_eq!(zero.or(one), Sv::known(1));
    // 0 | X = X (bit0)
    let r = zero.or(x_bit0);
    assert_eq!(r.x_mask & 1, 1);
    assert_eq!(r.val & 1, 0);
    // 1 | 0 = 1
    assert_eq!(one.or(zero), Sv::known(1));
    // 1 | 1 = 1
    assert_eq!(one.or(one), Sv::known(1));
    // 1 | X = 1 (known 1 dominates)
    let r = one.or(x_bit0);
    assert_eq!(r.x_mask & 1, 0);
    assert_eq!(r.val & 1, 1);
    // X | 0 = X
    let r = x_bit0.or(zero);
    assert_eq!(r.x_mask & 1, 1);
    // X | 1 = 1 (known 1 dominates)
    let r = x_bit0.or(one);
    assert_eq!(r.x_mask & 1, 0);
    assert_eq!(r.val & 1, 1);
    // X | X = X
    let r = x_bit0.or(x_bit0);
    assert_eq!(r.x_mask & 1, 1);
}

#[test]
fn sv_not_truth_table() {
    assert_eq!(Sv::known(0).not(), Sv::known(u64::MAX));
    assert_eq!(Sv::known(u64::MAX).not(), Sv::known(0));
    let x_bit0 = Sv { val: 0, x_mask: 1 };
    let r = x_bit0.not();
    assert_eq!(r.x_mask & 1, 1); // X stays X
    assert_eq!(r.val & 1, 0); // val is masked
}

#[test]
fn sv_size_of() {
    // 4-state Sv is exactly 2x the size of 2-state u64.
    assert_eq!(std::mem::size_of::<Sv>(), 16);
    assert_eq!(std::mem::size_of::<u64>(), 8);
    assert_eq!(std::mem::size_of::<Sv>(), 2 * std::mem::size_of::<u64>());
}

#[test]
fn measure_and_performance() {
    const N: u64 = 10_000_000;

    // 2-state baseline.
    let start = Instant::now();
    let mut acc2 = V2 { val: 0xFFFF };
    for i in 0..N {
        acc2 = acc2.and(V2 { val: i | 1 });
    }
    let elapsed_2state = start.elapsed();
    std::hint::black_box(acc2);

    // 4-state Sv.
    let start = Instant::now();
    let mut acc4 = Sv::known(0xFFFF);
    for i in 0..N {
        acc4 = acc4.and(Sv::known(i | 1));
    }
    let elapsed_4state = start.elapsed();
    std::hint::black_box(acc4);

    eprintln!("2-state AND x {N}: {:?}", elapsed_2state);
    eprintln!("4-state AND x {N}: {:?}", elapsed_4state);
    eprintln!(
        "ratio: {:.2}x",
        elapsed_4state.as_secs_f64() / elapsed_2state.as_secs_f64()
    );
}

#[test]
fn measure_code_size_delta() {
    // Simulate what the generated code looks like for a simple
    // expression: `y = a & b` where a, b, y are signals.

    // 2-state generated code (current AOT):
    let code_2state = r#"
        self.sig_prev[2] = self.sig[2];
        self.sig[2] = (self.sig[0]) & (self.sig[1]) & 0xFF;
    "#;

    // 4-state generated code (proposed):
    let code_4state = r#"
        self.sig_prev[2] = self.sig[2];
        let a = self.sig[0];
        let b = self.sig[1];
        let x_result = (a.x_mask | b.x_mask) & (a.val | a.x_mask) & (b.val | b.x_mask);
        let val_result = a.val & b.val & !x_result;
        self.sig[2] = Sv { val: val_result & 0xFF, x_mask: x_result & 0xFF };
    "#;

    eprintln!("2-state code bytes: {}", code_2state.len());
    eprintln!("4-state code bytes: {}", code_4state.len());
    eprintln!(
        "code size ratio: {:.2}x",
        code_4state.len() as f64 / code_2state.len() as f64
    );

    // The 4-state version is roughly 3-4x larger per operation.
    // For a design with N operations, the generated code grows by ~3-4x.
    // This is the fundamental tradeoff of 4-state representation.
}

#[test]
fn measure_struct_memory_delta() {
    // For a design with N signals, the Sim struct grows from N*8 bytes
    // to N*16 bytes (2x memory for signal storage).

    const N_SIGNALS: usize = 1000;

    let mem_2state = N_SIGNALS * std::mem::size_of::<u64>();
    let mem_4state = N_SIGNALS * std::mem::size_of::<Sv>();

    eprintln!("2-state signal memory ({N_SIGNALS} signals): {mem_2state} bytes");
    eprintln!("4-state signal memory ({N_SIGNALS} signals): {mem_4state} bytes");
    eprintln!("memory ratio: 2.00x");

    // Additionally, sig_prev and sig_nba arrays also double.
    // Total Sim struct memory roughly doubles.
}
