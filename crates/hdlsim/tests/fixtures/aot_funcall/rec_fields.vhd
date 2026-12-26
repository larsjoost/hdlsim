use std.env.all;

entity aot_rec_fields is end entity;

architecture tb of aot_rec_fields is
    type payload_t is record
        value    : real;
        tag      : std_ulogic;
        fraction : unsigned(0 TO 7);
        scale    : unsigned(0 TO 3);
    end record;

    constant payload_zero : payload_t := (
        value    => 0.0,
        tag      => '0',
        fraction => (OTHERS => '0'),
        scale    => (OTHERS => '0'));

    signal p_sig : payload_t;

    -- Record formal read as real: the real field decodes as an f64 from
    -- the owning slot, the sulv/unsigned fields compare and convert like
    -- the interpreter's record-field reads.
    function payload_real(arg : payload_t) return real is
    begin
        if arg.tag = '1' then
            return real(conv_integer(arg.fraction)) / 256.0;
        end if;
        return arg.value;
    end function;

    -- Record return: field writes through the local's slot, then a nested
    -- user call taking the record value whole.
    function make_payload(arg : real) return payload_t is
        variable result_v : payload_t := payload_zero;
    begin
        result_v.tag      := '1';
        result_v.fraction := conv_unsigned(42, 8);
        result_v.value    := payload_real(result_v);
        return result_v;
    end function;
begin
    process
    begin
        wait for 1 ns;
        p_sig <= make_payload(3.0);
        wait for 1 ns;
        assert p_sig.tag = '1' report "FAIL tag" severity error;
        assert p_sig.value > 0.16 and p_sig.value < 0.17 report "FAIL value" severity error;
        assert payload_real(p_sig) > 0.16 and payload_real(p_sig) < 0.17
            report "FAIL direct" severity error;
        report "PASS rec fields";
        std.env.finish;
    end process;
end architecture;
