//! A SystemVerilog interface and an interface-typed port are legal SV.
//!
//! Rule (IEEE 1800-2017 §25): an `interface ... endinterface` block declares
//! an interface; a module port may be typed by that interface name; a child
//! module accesses the interface's signals through the port name, and the
//! instantiation connects the interface instance by implicit port name.
//!
//! EXPECTED-RED bug spec (reference = Questa 2021.4 vlog/vsim on the same
//! fixture: compiles clean, prints IF_PORT_OK ack=1 and
//! SV_INTERFACE_PORT_DONE, exit 0). The assertions here pin the CORRECT
//! semantics and therefore fail under the current hdlsim: hdlsim rejects
//! the `interface` declaration outright ("expected `module`/`primitive` or
//! a compiler directive"), so the fixture cannot compile at all.
//!
//! Census context: a vendor FIFO model declares an SV interface and drives
//! its signals through an interface-typed port; hdlsim rejects the whole
//! vendor file, blocking every design that instantiates the model.

use std::path::PathBuf;
use std::process::Command;

fn run_tb() -> (String, String, Option<i32>) {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v_sv_interface_port/sv_interface_port.sv");
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .args([
            "run",
            "--no-aot",
            "--top",
            "sv_interface_port_tb",
            "--max-time",
            "1us",
            "--max-wall",
            "60s",
        ])
        .arg(&f)
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code(),
    )
}

#[test]
fn sv_interface_declaration_and_port_compile() {
    let (stdout, stderr, code) = run_tb();
    let combined = format!("{stdout}{stderr}");

    // RED: the interface declaration and the interface-typed port must
    // compile. hdlsim currently rejects the `interface` keyword at parse
    // time, so nothing downstream can ever pass.
    assert!(
        !combined.contains("error[E0301]"),
        "an SV `interface` declaration and an interface-typed port must \
         compile (reference: Questa 2021.4 compiles the same file clean) — \
         hdlsim rejects the `interface` declaration with E0301 \
         \"expected `module`/`primitive` or a compiler directive\"\n{combined}"
    );
    assert!(
        !combined.contains("error[E"),
        "the fixture must compile without errors\n{combined}"
    );

    // The connected interface instance must behave: the child sees the
    // parent's req through the port and drives ack back.
    assert!(
        stdout.contains("IF_PORT_OK ack=1"),
        "the child must see req through the interface port and drive ack \
         back (reference: Questa 2021.4 prints IF_PORT_OK ack=1)\n{combined}"
    );
    assert!(
        stdout.contains("SV_INTERFACE_PORT_DONE"),
        "the fixture must run to completion\n{combined}"
    );
    assert_eq!(
        code,
        Some(0),
        "a correct simulator passes this fixture\n{combined}"
    );
}
