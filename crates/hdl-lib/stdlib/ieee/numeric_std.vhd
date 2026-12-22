-- ieee.numeric_std — embedded subset of the IEEE 1076.3 package.
-- unsigned/signed are vector types over std_logic; the arithmetic and
-- comparison functions are kernel builtins in the lowerer, so these
-- declarations exist to make the names resolve through the normal pipeline.
package numeric_std is

    type unsigned is array (natural range <>) of std_logic;
    type signed   is array (natural range <>) of std_logic;

    -- Arithmetic on unsigned.
    function "+"   (l, r : unsigned) return unsigned;
    function "-"   (l, r : unsigned) return unsigned;
    function "*"   (l, r : unsigned) return unsigned;
    function "/"   (l, r : unsigned) return unsigned;
    function "mod" (l, r : unsigned) return unsigned;
    function "rem" (l, r : unsigned) return unsigned;
    function "abs" (l : unsigned) return unsigned;

    -- Arithmetic on signed.
    function "+"   (l, r : signed) return signed;
    function "-"   (l, r : signed) return signed;
    function "*"   (l, r : signed) return signed;
    function "abs" (l : signed) return signed;

    -- Relational operators.
    function "="  (l, r : unsigned) return boolean;
    function "/=" (l, r : unsigned) return boolean;
    function "<"  (l, r : unsigned) return boolean;
    function "<=" (l, r : unsigned) return boolean;
    function ">"  (l, r : unsigned) return boolean;
    function ">=" (l, r : unsigned) return boolean;
    function "="  (l, r : signed) return boolean;
    function "<"  (l, r : signed) return boolean;
    function ">"  (l, r : signed) return boolean;

    -- Resizing and conversions.
    function resize    (arg : unsigned; new_size : natural) return unsigned;
    function resize    (arg : signed; new_size : natural) return signed;
    function to_integer (arg : unsigned) return natural;
    function to_integer (arg : signed) return integer;
    function to_unsigned (arg : natural; size : natural) return unsigned;
    function to_signed   (arg : integer; size : natural) return signed;

    -- Wildcard equality (numeric_std M.1-M.5): '-' in either operand matches
    -- anything. VUnit/UVVM compare vectors with std_match constantly.
    function std_match (l, r : std_ulogic) return boolean;
    function std_match (l, r : unsigned) return boolean;
    function std_match (l, r : signed) return boolean;
    function std_match (l, r : std_logic_vector) return boolean;
    function std_match (l, r : std_ulogic_vector) return boolean;

    -- VHDL-2008 metavalue conversion on the numeric types (T.1/T.2).
    function to_01 (s : unsigned; xmap : std_ulogic := '0') return unsigned;
    function to_01 (s : signed; xmap : std_ulogic := '0') return signed;

    -- VHDL-2008 leftmost/rightmost metavalue search (A.39-A.42): index of
    -- the first/last element matching Y ('?' equality), -1 when none.
    function find_leftmost  (arg : unsigned; y : std_ulogic) return integer;
    function find_leftmost  (arg : signed; y : std_ulogic) return integer;
    function find_rightmost (arg : unsigned; y : std_ulogic) return integer;
    function find_rightmost (arg : signed; y : std_ulogic) return integer;

end package numeric_std;
