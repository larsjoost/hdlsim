//! Regression test for the reported `architecture for unknown entity` error:
//! the caret must point at the entity name (not the whole architecture line),
//! a `did you mean` help must suggest the similarly named entity from the
//! other file, and the rustc-style summary must end with a newline. A compile
//! error is a user-level diagnostic: the issue-reporting hint must not follow.

use std::path::{Path, PathBuf};
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", name))
}

/// Run `hdlsim check --no-color` on the files; the command must fail.
/// Returns stderr for the message assertions.
fn run_check_stderr(files: &[PathBuf]) -> String {
    let out = hdlsim()
        .arg("check")
        // --no-color: the test measures caret columns in the rendered text;
        // colors are on by default now (see tests/color.rs).
        .arg("--no-color")
        .args(files)
        .output()
        .expect("runs");
    assert!(!out.status.success());
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The caret must underline exactly the entity name on the architecture
/// line (same column, same width) — not the whole line.
fn assert_caret_under_name(stderr: &str) {
    let src_line = stderr
        .lines()
        .find(|l| l.contains("ARCHITECTURE rtl OF edge_detector IS"))
        .unwrap_or_else(|| panic!("source line missing:\n{}", stderr));
    let caret_line = stderr
        .lines()
        .find(|l| l.contains('^'))
        .unwrap_or_else(|| panic!("caret line missing:\n{}", stderr));
    let name_col = src_line.find("edge_detector").unwrap() - src_line.find('|').unwrap();
    let caret_col = caret_line.find('^').unwrap() - caret_line.find('|').unwrap();
    assert_eq!(name_col, caret_col, "caret not under the name:\n{}", stderr);
    assert_eq!(
        caret_line.chars().filter(|c| *c == '^').count(),
        "edge_detector".len(),
        "caret width:\n{}",
        stderr
    );
}

/// The `-->` header points at the name's line:column in the RTL source.
fn assert_location_points_at_name(stderr: &str, rtl: &Path) {
    let rtl_src = std::fs::read_to_string(rtl).unwrap();
    let (line_no, line) = rtl_src
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("OF edge_detector"))
        .unwrap();
    let col = line.find("edge_detector").unwrap() + 1;
    assert!(
        stderr.contains(&format!(":{}:{}", line_no + 1, col)),
        "expected location {}:{}:\n{}",
        line_no + 1,
        col,
        stderr
    );
}

#[test]
fn unknown_entity_error_points_at_name_and_ends_with_newline() {
    let entity = fixture("arch_unknown/edge_detector_entity.vhd");
    let rtl = fixture("arch_unknown/edge_detector_rtl.vhd");
    let stderr = run_check_stderr(&[entity, rtl.clone()]);
    assert!(
        stderr.contains("architecture for unknown entity 'edge_detector'"),
        "{}",
        stderr
    );
    assert_caret_under_name(&stderr);
    assert_location_points_at_name(&stderr, &rtl);

    // Did-you-mean help suggests the entity declared in the other file.
    assert!(
        stderr.contains("did you mean 'edge_detector_entity'?"),
        "{}",
        stderr
    );

    // The summary line ends with a newline. A compile error is a user-level
    // diagnostic, not a tool defect: the issue-reporting hint must not
    // follow it.
    assert!(
        stderr.contains("error: could not compile due to 1 previous error\n"),
        "{}",
        stderr
    );
    assert!(
        !stderr.contains("note: hdlsim"),
        "compile error must not print the issue-reporting hint:\n{}",
        stderr
    );
}

#[test]
fn cross_file_architecture_binds_in_either_order() {
    // The entity lives in edge_detector_entity.vhd, the architecture in a
    // separate file — `hdlsim check` must accept both command-line orders.
    let entity = fixture("arch_unknown/edge_detector_entity.vhd");
    let rtl = fixture("arch_unknown/edge_detector_rtl_ok.vhd");
    for args in [
        vec![rtl.clone(), entity.clone()],
        vec![entity.clone(), rtl.clone()],
    ] {
        let out = hdlsim().arg("check").args(&args).output().expect("runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "order {:?}: expected exit 0\n{}{}",
            args,
            String::from_utf8_lossy(&out.stdout),
            stderr
        );
        assert!(!stderr.contains("E0401"), "order {:?}: {}", args, stderr);
    }
}

#[test]
fn entity_in_unnamed_tree_file_resolves_on_demand() {
    // The architecture's entity lives in a sibling file that is NOT named on
    // the command line (the design tree's `_entity.vhd`/`_behavior.vhd`
    // split): the named file's directory is a search root, so the pending
    // architecture's entity must be resolved on demand — the way
    // elaboration-resolved instances are — instead of reporting E0401.
    let rtl = fixture("arch_split/scaler_rtl.vhd");
    let out = hdlsim().arg("check").arg(&rtl).output().expect("runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "expected exit 0\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr
    );
    assert!(!stderr.contains("E0401"), "{}", stderr);
}
