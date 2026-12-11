-- Bug-spec fixture: conv_integer on a record field of subtype signed.
--
-- Rule (ieee.std_logic_arith): conv_integer of a signed value returns its
-- two's-complement integer. A record field whose subtype is signed is
-- such a value, and the selected name's subtype must be honored when the
-- field is the conversion's argument — any range direction, any
-- assignment form; a subtype qualification at the call site must not be
-- needed to recover the sign.
--
-- Reference simulator output (Questa 2021.4):
--   FULL_INT=-202
--   SLICE_INT=-202
--   QUAL_INT=-202
--   COPY_INT=-202
--   CONV_MATRIX_DONE
--
-- Current hdlsim output:
--   FULL_INT=3894   -- 4096 - 202: the field's bits are converted as
--   SLICE_INT=3894  -- unsigned; the sign is lost at the call
--   QUAL_INT=3894
--   COPY_INT=-202   -- the stored value is correct: copying the field to
--                   -- a plain signed variable reads back signed
--   CONV_MATRIX_DONE

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

ENTITY tb_signed_field_conv IS
END ENTITY tb_signed_field_conv;

ARCHITECTURE sim OF tb_signed_field_conv IS

  CONSTANT C_PORT_W  : positive := 11;
  CONSTANT C_FIELD_W : positive := 12;

  TYPE fix_t IS RECORD
    data  : signed(0 TO C_FIELD_W - 1);
    valid : boolean;
  END RECORD fix_t;

  -- full-width assign of the signed value into the record field
  FUNCTION make_full
    RETURN fix_t IS
    VARIABLE r_v : fix_t;
  BEGIN
    r_v.data  := conv_signed(-202, C_FIELD_W);
    r_v.valid := true;
    RETURN r_v;
  END FUNCTION make_full;

  -- left-justified slice assign of a shorter signed value (LSB zero-fill)
  FUNCTION make_slice
    RETURN fix_t IS
    VARIABLE r_v : fix_t;
  BEGIN
    r_v.data := (OTHERS => '0');
    r_v.data(0 TO C_PORT_W - 1) := conv_signed(-101, C_PORT_W);
    r_v.valid := true;
    RETURN r_v;
  END FUNCTION make_slice;

BEGIN

  check : PROCESS
    VARIABLE full_v  : fix_t;
    VARIABLE slice_v : fix_t;
    VARIABLE copy_v  : signed(0 TO C_FIELD_W - 1);
  BEGIN
    full_v  := make_full;
    slice_v := make_slice;

    REPORT "FULL_INT=" & integer'image(conv_integer(full_v.data));
    REPORT "SLICE_INT=" & integer'image(conv_integer(slice_v.data));
    REPORT "QUAL_INT=" &
      integer'image(conv_integer(signed'(full_v.data)));

    copy_v := full_v.data;
    REPORT "COPY_INT=" & integer'image(conv_integer(copy_v));

    REPORT "CONV_MATRIX_DONE";
    WAIT;
  END PROCESS check;

END ARCHITECTURE sim;
