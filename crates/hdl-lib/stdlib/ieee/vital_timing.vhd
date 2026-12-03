-- Minimal VITAL_Timing (IEEE 1076.4-1995) support for vendor primitive
-- packages: Xilinx `unisim_VPKG.vhd` does `use IEEE.VITAL_Timing.all;` and
-- uses only the table-symbol enumeration (the state-table element type).
-- The symbol set is the full VITAL-95 `VitalTableSymbolType`.
package vital_timing is
  type VitalTableSymbolType is (
    '/', '\', 'P', 'N', 'r', 'f', 'p', 'n', 'R', 'F', '^', 'v', 'E', 'A',
    'D', '*', 'X', '0', '1', '-', 'B', 'Z', 'S');
end package vital_timing;
