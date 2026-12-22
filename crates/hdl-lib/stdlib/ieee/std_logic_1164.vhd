-- ieee.std_logic_1164 — embedded subset of the IEEE 1076.3 package.
-- Real VHDL source parsed by hdlsim's own front-end; the logic values and
-- the operator functions below are kernel builtins in the lowerer, so these
-- declarations exist to make the names resolve through the normal pipeline
-- (and to document the standard interface).
package std_logic_1164 is

    -- The nine VHDL logic values.
    type std_ulogic is ('U', 'X', '0', '1', 'Z', 'W', 'L', 'H', '-');

    -- The resolved subtype used for single signals.
    subtype std_logic is resolved std_ulogic;

    -- The standard utility subtypes (IEEE 1076.2-1996 std_logic_1164):
    -- resolved views of std_ulogic over the value subsets their names spell
    -- out. Vendor packages (e.g. std_logic_misc's reduce functions) declare
    -- their results as these. Declared without the LRM's range constraint —
    -- this embedded subset only needs the names to resolve through the
    -- normal pipeline (same style as `std_logic` above).
    subtype ux01  is resolved std_ulogic;
    subtype ux01z is resolved std_ulogic;
    subtype x01   is resolved std_ulogic;
    subtype x01z  is resolved std_ulogic;

    type std_ulogic_vector is array (natural range <>) of std_ulogic;
    type std_logic_vector is array (natural range <>) of std_logic;

    -- Logical operators on scalars.
    function "and"  (l : std_ulogic; r : std_ulogic) return std_ulogic;
    function "nand" (l : std_ulogic; r : std_ulogic) return std_ulogic;
    function "or"   (l : std_ulogic; r : std_ulogic) return std_ulogic;
    function "nor"  (l : std_ulogic; r : std_ulogic) return std_ulogic;
    function "xor"  (l : std_ulogic; r : std_ulogic) return std_ulogic;
    function "xnor" (l : std_ulogic; r : std_ulogic) return std_ulogic;
    function "not"  (l : std_ulogic) return std_ulogic;

    -- Logical operators on vectors.
    function "and"  (l : std_ulogic_vector; r : std_ulogic_vector) return std_ulogic_vector;
    function "or"   (l : std_ulogic_vector; r : std_ulogic_vector) return std_ulogic_vector;
    function "xor"  (l : std_ulogic_vector; r : std_ulogic_vector) return std_ulogic_vector;
    function "not"  (l : std_ulogic_vector) return std_ulogic_vector;

    -- Edge detection.
    function rising_edge  (signal s : std_logic) return boolean;
    function falling_edge (signal s : std_logic) return boolean;

    -- Conversions.
    function to_stdlogicvector  (s : bit_vector) return std_logic_vector;
    function to_stdulogicvector (s : bit_vector) return std_ulogic_vector;
    function to_bitvector       (s : std_logic_vector) return bit_vector;
    function to_x01             (s : std_ulogic) return std_ulogic;

    -- X detection (IEEE 1076-1993): TRUE iff the scalar is 'X' or 'W', or
    -- any element of the vector is 'X' or 'W'. Vendor RTL guards meta-
    -- value-sensitive conditions with it (e.g. a BRAM clear FSM's
    -- `... = NOT done_addr AND NOT IS_X(addr)`).
    function is_x (s : std_ulogic) return boolean;
    function is_x (s : std_ulogic_vector) return boolean;
    function is_x (s : std_logic_vector) return boolean;

    -- State-vector conversions (IEEE 1076.3-1997/2008): vendor RTL and
    -- verification libraries call these constantly (OSVVM's UART/spacewire
    -- cores guard every input with to_01, neorv32 converts with
    -- to_bit/to_stdulogic). Decl-only like the operators above — the names
    -- resolve through the normal pipeline.
    function to_01 (s : std_ulogic; xmap : std_ulogic := '0') return std_ulogic;
    function to_01 (s : std_ulogic_vector; xmap : std_ulogic := '0') return std_ulogic_vector;
    function to_01 (s : std_logic_vector; xmap : std_ulogic := '0') return std_logic_vector;
    function to_bit (s : std_ulogic; xmap : bit := '0') return bit;
    function to_stdulogic (b : bit) return std_ulogic;
    function to_x01 (s : std_ulogic_vector) return std_ulogic_vector;
    function to_x01 (s : std_logic_vector) return std_logic_vector;
    function to_x01z (s : std_ulogic) return std_ulogic;
    function to_x01z (s : std_ulogic_vector) return std_ulogic_vector;
    function to_x01z (s : std_logic_vector) return std_logic_vector;

    -- VHDL-2019: unresolved vector types (base of resolved vector subtypes).
    type unresolved_unsigned is array (natural range <>) of std_ulogic;
    type unresolved_signed is array (natural range <>) of std_ulogic;

end package std_logic_1164;

package body std_logic_1164 is

    -- std_ulogic metavalues carry no bit meaning: '0'/'L' read as 0,
    -- everything else as 1 is wrong, so the LRM maps them all to '0'.
    function to_bitvector (s : std_logic_vector) return bit_vector is
        variable result : bit_vector (s'range);
    begin
        for i in s'range loop
            if s(i) = '1' or s(i) = 'H' then
                result(i) := '1';
            else
                result(i) := '0';
            end if;
        end loop;
        return result;
    end function to_bitvector;

    function is_x (s : std_ulogic) return boolean is
    begin
        return (s = 'X') or (s = 'W');
    end function is_x;

    function is_x (s : std_ulogic_vector) return boolean is
        variable result : boolean := false;
    begin
        for i in s'range loop
            result := result or ((s(i) = 'X') or (s(i) = 'W'));
        end loop;
        return result;
    end function is_x;

    function is_x (s : std_logic_vector) return boolean is
        variable result : boolean := false;
    begin
        for i in s'range loop
            result := result or ((s(i) = 'X') or (s(i) = 'W'));
        end loop;
        return result;
    end function is_x;

end package body std_logic_1164;
