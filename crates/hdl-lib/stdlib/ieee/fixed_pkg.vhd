-- ieee.fixed_pkg — embedded subset of the IEEE 1076.3 fixed-point package.
-- The ufixed/sfixed types are simulated as f64 real values (the left/right
-- bounds are not modeled); the conversion/operator functions below resolve
-- to real arithmetic in the lowerer/simulator.
package fixed_pkg is

    type ufixed is range <>;
    type sfixed is range <>;

    -- Unresolved (array) forms from the 1076.3 package, referenced by some
    -- user code (`unresolved_ufixed`, `u_sfixed`).
    type unresolved_ufixed is array (natural range <>) of std_logic;
    type unresolved_sfixed is array (natural range <>) of std_logic;
    subtype u_sfixed is unresolved_sfixed;
    subtype u_ufixed is unresolved_ufixed;

    function to_ufixed (arg : real; left_index, right_index : in integer) return ufixed;
    function to_ufixed (arg : ufixed; left_index, right_index : in integer) return ufixed;
    function to_ufixed (arg : unsigned; left_index, right_index : in integer) return ufixed;
    function to_ufixed (arg : signed; left_index, right_index : in integer) return ufixed;
    function to_ufixed (arg : std_logic_vector; left_index, right_index : in integer) return ufixed;

    function to_sfixed (arg : real; left_index, right_index : in integer) return sfixed;
    function to_sfixed (arg : sfixed; left_index, right_index : in integer) return sfixed;
    function to_sfixed (arg : unsigned; left_index, right_index : in integer) return sfixed;
    function to_sfixed (arg : signed; left_index, right_index : in integer) return sfixed;
    function to_sfixed (arg : std_logic_vector; left_index, right_index : in integer) return sfixed;

    function to_real (arg : ufixed) return real;
    function to_real (arg : sfixed) return real;

    function resize (arg : ufixed; left_index, right_index : in integer) return ufixed;
    function resize (arg : sfixed; left_index, right_index : in integer) return sfixed;

    -- String conversions (fixed_generic_pkg's from_* family): binary/octal/
    -- hex strings with explicit left/right indices. Decl-only.
    function from_string (bstring : string; left_index, right_index : in integer) return ufixed;
    function from_string (bstring : string; left_index, right_index : in integer) return sfixed;
    function from_ostring (ostring : string; left_index, right_index : in integer) return ufixed;
    function from_ostring (ostring : string; left_index, right_index : in integer) return sfixed;
    function from_hstring (hstring : string; left_index, right_index : in integer) return ufixed;
    function from_hstring (hstring : string; left_index, right_index : in integer) return sfixed;

    -- 1/arg with the result range derived from the argument's range.
    function reciprocal (arg : ufixed) return ufixed;
    function reciprocal (arg : sfixed) return sfixed;

end package fixed_pkg;
