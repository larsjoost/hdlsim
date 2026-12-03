-- Minimal VITAL_Timing (IEEE 1076.4-1995) support for vendor primitive
-- packages: Xilinx `unisim_VPKG.vhd` does `use IEEE.VITAL_Timing.all;` and
-- uses only the table-symbol enumeration (the state-table element type).
-- The symbol set is the full VITAL-95 `VitalTableSymbolType`.
--
-- Third-party VITAL_Primitives specs (e.g. the GHDL corpus copy) pull the
-- standard's delay/result-map type surface through the same use clause, so
-- the declaration shapes below mirror IEEE 1076.4-1995 VITAL_Timing:
-- transition-indexed delay arrays (2/6/12 elements), unconstrained delay
-- arrays, the std_logic_vector width subtypes, and the result maps indexed
-- by std_ulogic ranges (the UX01/UX01Z ranges spelled out, since the
-- builtin std_logic_1164 does not define those subtypes).
package vital_timing is
  type VitalTableSymbolType is (
    '/', '\', 'P', 'N', 'r', 'f', 'p', 'n', 'R', 'F', '^', 'v', 'E', 'A',
    'D', '*', 'X', '0', '1', '-', 'B', 'Z', 'S');

  -- Delay types. The standard indexes them by VitalTransitionType; the
  -- shapes here are the equivalent ranges: 01 -> 2, 01Z -> 6, 01ZX -> 12.
  subtype VitalDelayType is time;
  type VitalDelayType01 is array (0 to 1) of time;
  type VitalDelayType01Z is array (0 to 5) of time;
  type VitalDelayType01ZX is array (0 to 11) of time;
  type VitalDelayArrayType is array (natural range <>) of time;
  type VitalDelayArrayType01 is array (natural range <>) of VitalDelayType01;
  type VitalDelayArrayType01Z is array (natural range <>) of VitalDelayType01Z;
  type VitalDelayArrayType01ZX is array (natural range <>) of VitalDelayType01ZX;

  -- Width subtypes used by primitive port lists.
  subtype std_logic_vector2 is std_logic_vector(1 downto 0);
  subtype std_logic_vector3 is std_logic_vector(2 downto 0);
  subtype std_logic_vector4 is std_logic_vector(3 downto 0);
  subtype std_logic_vector8 is std_logic_vector(7 downto 0);

  -- Result maps over std_ulogic ranges ('U'..'1' is UX01, 'U'..'Z' is
  -- UX01Z) and their defaults.
  type VitalOutputMapType is array (std_ulogic) of std_ulogic;
  type VitalResultMapType is array (std_ulogic range 'U' to '1') of std_ulogic;
  type VitalResultZMapType is array (std_ulogic range 'U' to 'Z') of std_ulogic;
  constant VitalDefaultOutputMap : VitalOutputMapType := "UX01ZWLH-";
  constant VitalDefaultResultMap : VitalResultMapType := ('U', 'X', '0', '1');
  constant VitalDefaultResultZMap : VitalResultZMapType :=
    ('U', 'X', '0', '1', 'Z');
end package vital_timing;
