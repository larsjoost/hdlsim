-- A function taking and returning an array of vectors (element slice
-- reads, whole-element writes, an array-typed local) is ordinary
-- deterministic VHDL: the interpreter executes it correctly, so the AOT
-- funcall subset must admit the shape and generate the body rather
-- than rejecting it.
--
-- Current wrong output (AOT): "row_from_bits: unsupported expression
-- (expression)" at the element-indexed write inside the body — the
-- variable-class signature is admitted but the body walk rejects the
-- array-of-vectors element access. (A signal-class array formal is
-- rejected even earlier, at the signature gate.)

use std.env.all;
use ieee.std_logic_1164.all;

entity aot_array_of_vectors_func is end entity;

architecture tb of aot_array_of_vectors_func is
    type cell_t is array (natural range <>) of std_ulogic;
    type cell_row_t is array (natural range <>) of std_ulogic_vector(0 to 3);
    subtype flat_t is std_ulogic_vector(0 to 7);

    -- Split a flat vector into 4-bit cells.
    function row_from_bits (raw : std_ulogic_vector(0 to 7)) return cell_row_t is
        variable row_v : cell_row_t(0 to 1);
    begin
        for i in row_v'range loop
            row_v(i) := raw(i*4 to i*4 + 3);
        end loop;
        return row_v;
    end function;

    -- Read the cells back whole: the inverse direction.
    function bits_from_row (row : cell_row_t) return flat_t is
        variable raw_v : std_ulogic_vector(0 to 7) := (others => '0');
    begin
        for i in row'range loop
            raw_v(i*4 to i*4 + 3) := row(i);
        end loop;
        return raw_v;
    end function;
begin
    process
        variable flat_v : flat_t := "11000011";
        variable row_v  : cell_row_t(0 to 1);
        variable back_v : std_ulogic_vector(0 to 7);
    begin
        row_v := row_from_bits(flat_v);
        assert row_v(0) = "1100" report "FAIL row0" severity failure;
        assert row_v(1) = "0011" report "FAIL row1" severity failure;
        back_v := bits_from_row(row_v);
        assert back_v = flat_v report "FAIL round trip" severity failure;
        report "PASS array of vectors func";
        std.env.finish;
    end process;
end architecture;
