-- Minimal VITAL_Primitives (IEEE 1076.4-1995) support for vendor primitive
-- packages: Xilinx `unisim_VPKG.vhd` does `use IEEE.VITAL_Primitives.all;`
-- and uses only the 2-D state-table type. Mirrors the real VITAL-95 layout:
-- the element is the state-symbol subtype of `VitalTableSymbolType`.
library ieee;
use ieee.vital_timing.all;

package vital_primitives is
  subtype VitalStateSymbolType is VitalTableSymbolType range '/' to 'S';
  type VitalStateTableType is array (natural range <>, natural range <>)
    of VitalStateSymbolType;
end package vital_primitives;
