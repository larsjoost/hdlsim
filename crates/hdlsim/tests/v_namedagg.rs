//! Named-choice aggregates must address the chosen element (bugs 33/34).
//!
//! Rule (LRM 9.3.3, array aggregates): in `(2 => '1', OTHERS => '0')` the
//! named choice selects index 2 of the target's own index range, for variable
//! initializers and signal assignments alike, regardless of range direction
//! and whether the element type is builtin or user-declared.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
//! V1/V2/V3 variable initializers read element 2 = '1' (hdlsim: all '0' —
//! the named choice lands nowhere); S1 signal assign to a builtin
//! std_logic_vector(3 downto 0) reads sd(2) = '1' (hdlsim: '0'; the
//! to-ranged and user-array signal paths are correct).

use std::path::PathBuf;
use std::process::Command;

fn run_tb_stdout() -> String {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v_namedagg");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args(["run", "--no-aot", "--top", "tb_namedagg"])
        .arg(dir.join("tb_namedagg.vhd"))
        .current_dir(&dir)
        .output()
        .expect("runs");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn named_choice_aggregates_address_the_chosen_element() {
    let stdout = run_tb_stdout();

    // V1/V3 print a downto range as (3,2,1,0); V2 prints a to-range as
    // (0,1,2,3) — element 2 is the second resp. third printed element.
    for (tag, want) in [
        ("V1 dn=", "('0','1','0','0')"),
        ("V2 to=", "('0','0','1','0')"),
        ("V3 slv=", "('0','1','0','0')"),
    ] {
        let line = stdout
            .lines()
            .find(|l| l.contains(tag))
            .unwrap_or_else(|| panic!("{tag} report present"));
        let pos = line.find(tag).expect("tag in line");
        assert_eq!(
            line[pos + tag.len()..].trim(),
            want,
            "{tag}named-choice initializer must set element 2"
        );
    }

    let s1 = stdout
        .lines()
        .find(|l| l.contains("S1 "))
        .expect("S1 report present");
    assert!(
        s1.contains("sd2='1'"),
        "builtin downto signal named-choice assign must set sd(2), got: {s1}"
    );
    assert!(
        s1.contains("su2='1'") && s1.contains("bd2='1'"),
        "to-ranged and user-array signal paths must stay correct, got: {s1}"
    );

    let g1 = stdout
        .lines()
        .find(|l| l.contains("G1 "))
        .expect("G1 report present");
    let g1_tag = "G1 pos=";
    let g1_pos = g1.find(g1_tag).expect("tag in line");
    assert_eq!(
        g1[g1_pos + g1_tag.len()..].trim(),
        "('0','1','0','0')",
        "guard: positional initializer must stay correct"
    );
    let g2 = stdout
        .lines()
        .find(|l| l.contains("G2 "))
        .expect("G2 report present");
    assert!(
        g2.contains("('1','1','1','1')"),
        "guard: others-only initializer must stay correct, got: {g2}"
    );
}
