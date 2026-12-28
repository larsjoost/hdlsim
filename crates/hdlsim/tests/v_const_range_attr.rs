//! Attribute 'range on a constant vector must yield the full index range.
//!
//! Rule (IEEE 1076-1993/2008 attribute rules): for a constant object of an
//! array subtype, N'range is the discrete range of N's subtype — a loop
//! `FOR i IN N'range LOOP ... N(i) ...` must visit every element, exactly
//! as direct indexing N(i) and N'length already do. This holds for
//! constants built by subprogram calls (conv_signed of an integer
//! expression) as much as for literal constants, and for ascending as
//! well as descending index ranges.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture,
//! all rows passing):
//! - R9 and R10 (the census shape): an inline loop over a conv_signed
//!   CONSTANT's 'range must accumulate all 19 bits (312049 / 123456).
//!   hdlsim evaluates 'range of a constant vector as a single-element
//!   range, so the loop sees only element 0 (prints 262144 / 0).
//! - R4: same for a std_logic_vector literal constant (prints 0 instead
//!   of 104857).
//! - R3: a descending-range formal inside a function loses all but one
//!   element (prints 1 instead of 312049).
//! - Controls R1/R2 (an ascending-range formal inside a function),
//!   R5 (explicit bounds), R6 ('length = 19), R7 (direct indexing of
//!   both ends) and R8 (descending explicit bounds) already pass.
//!
//! Census context: a hyperbolic-CORDIC design builds each pipeline
//! stage's rotation constant by iterating 'range over a conv_signed
//! constant of an integer(ARCTANH(...)) expression; with only element 0
//! visible every stage constant degenerates and the square-root CORDIC
//! diverges from the reference simulator on every sample (the checker
//! reports a constant ~800% error) while the design's done/ok handshake
//! never completes.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_const_range_attr/const_range_attr.vhd");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "const_range_attr"])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn const_range_attr_inline_signed_loop_covers_all_elements() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R9=true",
            "an inline 'range loop over conv_signed(C_PHASE_NUM, 19) \
             must accumulate all 19 bits (312049), not just element 0 \
             (262144)",
        ),
        (
            "R10=true",
            "an inline 'range loop over conv_signed(123456, 19) must \
             accumulate all 19 bits (123456), not just element 0 (0)",
        ),
        (
            "R4=true",
            "an inline 'range loop over a std_logic_vector literal \
             constant must accumulate all 19 bits (104857), not just \
             element 0 (0)",
        ),
    ] {
        assert!(
            stdout.contains(row),
            "'range of a constant vector must yield the full subtype \
             range: {why}\n{}{}",
            stdout,
            stderr
        );
    }
}

#[test]
fn const_range_attr_descending_formal_covers_all_elements() {
    let (stdout, stderr) = run_tb();
    assert!(
        stdout.contains("R3=true"),
        "a descending-range formal's 'range inside a function must cover \
         all elements (312049), not just one (1)\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn const_range_attr_controls_stay_clean() {
    let (stdout, stderr) = run_tb();
    for (row, why) in [
        (
            "R1=true",
            "control: an ascending-range formal's 'range already covers \
             all elements",
        ),
        (
            "R2=true",
            "control: an ascending-range formal with a literal-arg \
             constant already covers all elements",
        ),
        ("R5=true", "control: explicit bounds already work"),
        ("R6=true", "control: 'length of the constant is already 19"),
        (
            "R7=true",
            "control: direct indexing of both ends already works",
        ),
        (
            "R8=true",
            "control: descending explicit bounds already work",
        ),
    ] {
        assert!(stdout.contains(row), "{why}\n{}{}", stdout, stderr);
    }
    assert!(
        stdout.contains("RANGE_COMP_DONE"),
        "the probe process must run to completion\n{}{}",
        stdout,
        stderr
    );
}
