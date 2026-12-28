//! Array-of-vector element indexing, function-slot shape capture,
//! real-typed port kinds, and unconstrained-formal shape regress:
//!
//! - `sig(k)` on a 1-D array of multi-bit elements selects the whole
//!   element (not one bit of element 0), and a concat with a slice of it
//!   keeps 32-bit elements.
//! - A function call must capture the declared signals' widths before
//!   installing its slot widths — slot ids alias signal ids, and a
//!   post-install capture wrote slot widths over real objects.
//! - A real-typed port keeps `SigKind::Real`, so an expression actual
//!   bridged through the hidden port signal does not quantize the f64.
//! - A shape-bound (unconstrained) formal's frame value keeps the
//!   actual's width, so `'length` inside the function reports the
//!   actual's element count (padded formals made `data'length` read the
//!   declared slot width and drove dynamic slices out of range).

use std::path::PathBuf;
use std::process::Command;

fn hdlsim() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    c.arg("--no-cache");
    c
}

fn run_fixture(top: &str, fixture: &str) -> (std::process::Output, String, String) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture);
    let out = hdlsim()
        .args(["run", "--no-aot", "--top", top, "--max-time", "100ns"])
        .arg(&f)
        .output()
        .expect("runs");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    (out, stdout, stderr)
}

#[test]
fn function_slot_install_keeps_array_signal_widths() {
    let (out, stdout, stderr) = run_fixture("tb_fn_slot_shape", "vhdl_fn_slot_shape_tb.vhd");
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PROBE PASS"),
        "expected PROBE PASS in output\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn array_of_vector_element_read_selects_whole_element() {
    let (out, stdout, stderr) = run_fixture("tb_arr_vec_elem", "vhdl_arr_vec_elem_tb.vhd");
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PROBE PASS"),
        "expected PROBE PASS in output\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn real_in_port_expression_actual_keeps_f64() {
    let (out, stdout, stderr) = run_fixture("tb_real_port_actual", "vhdl_real_port_actual_tb.vhd");
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PROBE PASS"),
        "expected PROBE PASS in output\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn unconstrained_formal_length_reports_actual_width() {
    let (out, stdout, stderr) = run_fixture(
        "tb_unconstrained_formal_len",
        "vhdl_unconstrained_formal_len_tb.vhd",
    );
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PROBE PASS"),
        "expected PROBE PASS in output\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn constrained_formal_of_array_type_keeps_static_element_order() {
    let (out, stdout, stderr) =
        run_fixture("tb_constrained_formal", "vhdl_constrained_formal_tb.vhd");
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("last=0"),
        "expected constrained-formal element order intact (last=0)\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn multidim_formal_writes_and_copyback_keep_element_order() {
    let (out, stdout, stderr) = run_fixture("tb_multidim_formal", "vhdl_multidim_formal_tb.vhd");
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PROBE PASS rows=2,4"),
        "expected both rows intact in output\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn mem_row_actual_picks_exact_width_overload() {
    let (out, stdout, stderr) =
        run_fixture("tb_mem_elem_overload", "vhdl_mem_elem_overload_tb.vhd");
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PROBE PASS row overload"),
        "expected the row_t overload to take the mem element actual\n{}{}",
        stdout,
        stderr
    );
}

#[test]
fn nested_field_index_walks_record_path() {
    let (out, stdout, stderr) =
        run_fixture("tb_nested_field_index", "vhdl_nested_field_index_tb.vhd");
    assert!(
        out.status.success(),
        "expected exit 0, got {:?}\n{}{}",
        out.status,
        stdout,
        stderr
    );
    assert!(
        stdout.contains("PROBE PASS nested field index"),
        "expected r.re.mant(0)/r.re.exp(0) to read through the nested field path\n{}{}",
        stdout,
        stderr
    );
}
