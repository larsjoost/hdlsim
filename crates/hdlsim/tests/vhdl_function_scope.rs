//! Unit-scoped function resolution: same-name functions declared in
//! different declarative regions of one file must not collapse — a call
//! executes the body of the region that encloses it (arch-local hides
//! package-level), matching per-region visibility in the LRM.

use hdl_ir::elab;
use hdl_sim::{Observer, SimEvent, Simulator};
use hdlsim::compile::compile_paths;
use std::sync::{Arc, Mutex};

struct Messages(Arc<Mutex<Vec<String>>>);
impl Observer for Messages {
    fn on_event(&mut self, ev: &SimEvent) {
        if let SimEvent::Message { text, .. } = ev {
            self.0.lock().unwrap().push(text.clone());
        }
    }
}

/// Compile and run a single VHDL file with top entity `tb`; returns the
/// transcript of `report` messages.
fn run_vhdl(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("hdlsim_fnscope_{}_{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("tb.vhd");
    std::fs::write(&f, src).unwrap();
    let compiled = compile_paths(&[f]);
    assert!(!compiled.has_errors(), "{}", compiled.render_diags());
    let flat = elab::elaborate(&compiled.design, "tb").unwrap();
    let mut sim = Simulator::new(flat);
    let msgs = Arc::new(Mutex::new(Vec::new()));
    sim.add_observer(Box::new(Messages(msgs.clone())));
    sim.run(10_000_000_000);
    let log = msgs.lock().unwrap().join("\n");
    let _ = std::fs::remove_dir_all(&dir);
    log
}

#[test]
fn nested_arch_local_same_name_fns_do_not_collapse() {
    // `top` and `child` each declare an arch-local `pick` with a different
    // body. The child's call must execute the child's body (111), not the
    // enclosing unit's (222) — the lowerer keys functions per declarative
    // region, so same-name arch-local functions in one hierarchy stay
    // distinct.
    let log = run_vhdl(
        "nested_fns",
        r#"
entity child is
end entity;

architecture rtl of child is
  function pick return integer is
  begin
    return 111;
  end function;
begin
  process
  begin
    report "child_pick=" & integer'image(pick);
    wait;
  end process;
end architecture;

entity tb is
end entity;

architecture rtl of tb is
  function pick return integer is
  begin
    return 222;
  end function;
begin
  process
  begin
    report "top_pick=" & integer'image(pick);
    wait;
  end process;
  inst : entity work.child;
end architecture;
"#,
    );
    assert!(
        log.contains("child_pick=111") && log.contains("top_pick=222"),
        "each unit must execute its own same-name function, got:\n{}",
        log
    );
}

#[test]
fn arch_local_fn_hides_package_fn() {
    // A package declares `pick` returning 5; the architecture re-declares a
    // local `pick` returning 9. The arch's bare call must resolve to the
    // local body (region-enclosed declaration wins over the used package).
    let log = run_vhdl(
        "hide_pkg_fn",
        r#"
package pk is
  function pick return integer;
end package;

package body pk is
  function pick return integer is
  begin
    return 5;
  end function;
end package body;

use work.pk.all;

entity tb is
end entity;

architecture rtl of tb is
  function pick return integer is
  begin
    return 9;
  end function;
begin
  process
  begin
    report "local_pick=" & integer'image(pick);
    wait;
  end process;
end architecture;
"#,
    );
    assert!(
        log.contains("local_pick=9"),
        "the arch-local declaration must hide the package-level homograph, got:\n{}",
        log
    );
}
