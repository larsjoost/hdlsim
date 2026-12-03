-- A multi-level selected-name chain ending in an index (`r.inner.mant(k)`)
-- lowered as a call to the final field's name (`mant(k)`), dropping the
-- record walk entirely: no user function of that name exists, so the
-- runtime call resolved to X and every `record.field.field(0)`-style read
-- (the float datapath's `is_normalized` mantissa test) saw 'x'. The chain
-- must lower as nested field selects, with the final element read remapped
-- by the field's direction (an ascending field addresses the value's high
-- end; a descending low-bound-0 field keeps the raw bit read).
ENTITY tb_nested_field_index IS
END ENTITY tb_nested_field_index;

ARCHITECTURE sim OF tb_nested_field_index IS
  SUBTYPE mant_t IS unsigned(0 TO 7);
  SUBTYPE expd_t IS unsigned(7 DOWNTO 0);
  TYPE inner_t IS RECORD
    mant : mant_t;
    exp  : expd_t;
  END RECORD inner_t;
  TYPE outer_t IS RECORD
    re : inner_t;
    im : inner_t;
  END RECORD outer_t;

  SIGNAL r    : outer_t;
  SIGNAL m0   : std_ulogic := 'x';
  SIGNAL m7   : std_ulogic := 'x';
  SIGNAL d0   : std_ulogic := 'x';
  SIGNAL done : boolean    := false;
BEGIN
  r.re.mant <= to_unsigned(16#A0#, 8);  -- 1010 0000
  r.re.exp  <= to_unsigned(16#81#, 8);
  r.im.mant <= to_unsigned(16#0F#, 8);

  m0 <= r.re.mant(0);  -- ascending: element 0 is the value's MSB
  m7 <= r.re.mant(7);
  d0 <= r.re.exp(0);   -- descending from 7: element 0 is the LSB

  PROCESS IS
  BEGIN
    WAIT FOR 5 ns;
    done <= true;
    IF (m0 = '1' AND m7 = '0' AND d0 = '1') THEN
      REPORT "PROBE PASS nested field index";
    ELSE
      REPORT "PROBE FAIL m0=" & std_ulogic'image(m0)
        & " m7=" & std_ulogic'image(m7)
        & " d0=" & std_ulogic'image(d0) SEVERITY failure;
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
