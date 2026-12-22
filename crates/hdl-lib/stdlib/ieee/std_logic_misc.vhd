-- ieee.std_logic_misc — embedded subset of the Synopsys std_logic_misc
-- package (the reduction functions later standardized in VHDL-2008
-- std_logic_1164). Decl-only like the other embedded subsets: the names
-- resolve through the normal pipeline (GHDL's synth reduction tests and
-- vendor RTL `use ieee.std_logic_misc.all` for these).
package std_logic_misc is
    use ieee.std_logic_1164.all;

    -- Reduction operators: one ux01 result for the whole vector.
    function and_reduce (arg : std_logic_vector) return std_ulogic;
    function and_reduce (arg : std_ulogic_vector) return std_ulogic;
    function nand_reduce (arg : std_logic_vector) return std_ulogic;
    function nand_reduce (arg : std_ulogic_vector) return std_ulogic;
    function or_reduce (arg : std_logic_vector) return std_ulogic;
    function or_reduce (arg : std_ulogic_vector) return std_ulogic;
    function nor_reduce (arg : std_logic_vector) return std_ulogic;
    function nor_reduce (arg : std_ulogic_vector) return std_ulogic;
    function xor_reduce (arg : std_logic_vector) return std_ulogic;
    function xor_reduce (arg : std_ulogic_vector) return std_ulogic;
    function xnor_reduce (arg : std_logic_vector) return std_ulogic;
    function xnor_reduce (arg : std_ulogic_vector) return std_ulogic;

end package std_logic_misc;
