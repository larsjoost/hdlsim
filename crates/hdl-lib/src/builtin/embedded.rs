//! The embedded standard-library source tables (`std`, `ieee`,
//! `ieee_proposed`), compiled into the binary with `include_str!` and parsed
//! through the normal parse/lower pipeline like any other library. The
//! tables are plain data; the provider selection logic lives in the parent
//! module (`stdlib_providers`).

use crate::providers::EmbeddedProvider;

/// The `std` library: `standard`, `env`, `textio`.
static STD_UNITS: &[(&str, &str)] = &[
    ("standard", include_str!("../../stdlib/std/standard.vhd")),
    ("env", include_str!("../../stdlib/std/env.vhd")),
    ("textio", include_str!("../../stdlib/std/textio.vhd")),
];

/// The `ieee` library: the common synthesis/simulation packages.
static IEEE_UNITS: &[(&str, &str)] = &[
    (
        "std_logic_1164",
        include_str!("../../stdlib/ieee/std_logic_1164.vhd"),
    ),
    (
        "numeric_std",
        include_str!("../../stdlib/ieee/numeric_std.vhd"),
    ),
    (
        "std_logic_arith",
        include_str!("../../stdlib/ieee/std_logic_arith.vhd"),
    ),
    (
        "std_logic_signed",
        include_str!("../../stdlib/ieee/std_logic_signed.vhd"),
    ),
    (
        "std_logic_unsigned",
        include_str!("../../stdlib/ieee/std_logic_unsigned.vhd"),
    ),
    (
        "std_logic_textio",
        include_str!("../../stdlib/ieee/std_logic_textio.vhd"),
    ),
    (
        "std_logic_misc",
        include_str!("../../stdlib/ieee/std_logic_misc.vhd"),
    ),
    ("fixed_pkg", include_str!("../../stdlib/ieee/fixed_pkg.vhd")),
    ("float_pkg", include_str!("../../stdlib/ieee/float_pkg.vhd")),
    (
        "fixed_float_types",
        include_str!("../../stdlib/ieee/fixed_float_types.vhd"),
    ),
    (
        "fixed_generic_pkg",
        include_str!("../../stdlib/ieee/fixed_generic_pkg.vhd"),
    ),
    (
        "float_generic_pkg",
        include_str!("../../stdlib/ieee/float_generic_pkg.vhd"),
    ),
    ("math_real", include_str!("../../stdlib/ieee/math_real.vhd")),
    (
        "math_complex",
        include_str!("../../stdlib/ieee/math_complex.vhd"),
    ),
    (
        "numeric_bit",
        include_str!("../../stdlib/ieee/numeric_bit.vhd"),
    ),
    (
        "numeric_bit_unsigned",
        include_str!("../../stdlib/ieee/numeric_bit_unsigned.vhd"),
    ),
    (
        "numeric_std_unsigned",
        include_str!("../../stdlib/ieee/numeric_std_unsigned.vhd"),
    ),
    (
        "ieee_std_context",
        include_str!("../../stdlib/ieee/std_context.vhd"),
    ),
    (
        "vital_timing",
        include_str!("../../stdlib/ieee/vital_timing.vhd"),
    ),
    (
        "vital_primitives",
        include_str!("../../stdlib/ieee/vital_primitives.vhd"),
    ),
];

/// `ieee_proposed`: the pre-2008 name of the same packages
/// (`library ieee_proposed`).
static IEEE_PROPOSED_UNITS: &[(&str, &str)] = &[
    ("fixed_pkg", include_str!("../../stdlib/ieee/fixed_pkg.vhd")),
    ("float_pkg", include_str!("../../stdlib/ieee/float_pkg.vhd")),
    (
        "fixed_float_types",
        include_str!("../../stdlib/ieee/fixed_float_types.vhd"),
    ),
    (
        "fixed_generic_pkg",
        include_str!("../../stdlib/ieee/fixed_generic_pkg.vhd"),
    ),
    (
        "float_generic_pkg",
        include_str!("../../stdlib/ieee/float_generic_pkg.vhd"),
    ),
    (
        "standard_additions",
        include_str!("../../stdlib/ieee_proposed/standard_additions.vhd"),
    ),
];

/// The embedded stdlib: `(unit name, source)` per library.
pub(super) fn embedded_stdlib() -> Vec<EmbeddedProvider> {
    vec![
        EmbeddedProvider::new("std", STD_UNITS),
        EmbeddedProvider::new("ieee", IEEE_UNITS),
        EmbeddedProvider::new("ieee_proposed", IEEE_PROPOSED_UNITS),
    ]
}
