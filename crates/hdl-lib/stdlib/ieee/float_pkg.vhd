-- ieee.float_pkg — embedded subset of the IEEE 1076.3 floating-point package.
-- The float type is simulated as an f64 real value (exponent/fraction widths
-- are not modeled); the conversion functions resolve to real arithmetic.
package float_pkg is

    type float is range <>;

    subtype float32 is float(8 downto -149);
    subtype float64 is float(11 downto -1074);

    function to_float (arg : real) return float;
    function to_float (arg : real; exp_width, frac_width : in integer) return float;
    function to_float (arg : integer) return float;
    function to_float (arg : std_logic_vector; exp_width, frac_width : in integer) return float;

    function to_real (arg : float) return real;
    function to_integer (arg : float) return integer;

    function resize (arg : float; exp_width, frac_width : in integer) return float;

    -- Unresolved (array) form, referenced by conversion-heavy user code.
    type unresolved_float is array (natural range <>) of std_logic;

    -- Vector view of a float (float_generic_pkg's to_sulv family). Decl-only.
    function to_sulv (arg : float) return std_ulogic_vector;
    function to_sulv (arg : unresolved_float) return std_ulogic_vector;

end package float_pkg;
