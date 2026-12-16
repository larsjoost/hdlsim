-- EXPECTED-RED fixture: record-type equality must compare element
-- VALUES, not collapse to a constant result.
--
-- Rule (IEEE 1076-1993/2008, relational operators on composite types):
-- the implicitly declared "=" for a record type returns true only when
-- ALL corresponding elements are equal, and "/=" is its complement.
-- A record whose second element differs must compare unequal — the
-- result must never depend on whether an operand is written as a name
-- (variable or constant) or as a literal aggregate.
--
-- Red rows (hdlsim): every comparison of a real-element record against
-- a NAME operand returns true ("/=" returns false), e.g.
--   EQ1  p_j(0.0, 1.0) = origin(0.0, 0.0) — true, want false
--   AGG1 pair_t'(0.0, 1.0) = origin       — true, want false
--   EQI  p_i(1.0, 0.0) = origin           — true, want false
--   EQV  p_j = p_z                        — true, want false
--   NEQ  p_j /= origin                    — false, want true
-- Control rows:
--   EQ0  p_z(0.0, 0.0) = origin           — works today
--   AA   p_j = pair_t'(0.0, 1.0)          — works today (aggregate
--       operand)
--   CC   origin = origin                  — works today
--   INT1 an integer-element record (0, 1) = (0, 0) — works today (the
--       defect is specific to real-element records)
--
-- Reference (Questa 2021.4, same fixture): all rows pass,
-- RECORD_EQ_DONE, 0 errors.
--
-- Census context: a downstream IEEE math_complex EXP computes
-- (1.0, 0.0) for every argument because its first special case
-- (`if Z = MATH_CZERO`) matches every Z; a DFT-style checker built on
-- that EXP sees a flat spectrum. The constants themselves read back
-- correctly — only the record comparison is wrong.

ENTITY record_eq_probe IS
END ENTITY;

ARCHITECTURE sim OF record_eq_probe IS
  TYPE pair_t IS RECORD
    x : real;
    y : real;
  END RECORD;
  TYPE int_pair_t IS RECORD
    a : integer;
    b : integer;
  END RECORD;
  CONSTANT origin : pair_t := pair_t'(0.0, 0.0);
  CONSTANT int_zero : int_pair_t := int_pair_t'(0, 0);
BEGIN
  MAIN : PROCESS
    VARIABLE p_j : pair_t := pair_t'(0.0, 1.0);
    VARIABLE p_i : pair_t := pair_t'(1.0, 0.0);
    VARIABLE p_z : pair_t := pair_t'(0.0, 0.0);
    VARIABLE int_one : int_pair_t := int_pair_t'(0, 1);
    VARIABLE r : boolean;
  BEGIN
    r := p_j = origin;
    REPORT "EQ1: " & boolean'image(r);
    r := pair_t'(0.0, 1.0) = origin;
    REPORT "AGG1: " & boolean'image(r);
    r := p_z = origin;
    REPORT "EQ0: " & boolean'image(r);
    r := p_i = origin;
    REPORT "EQI: " & boolean'image(r);
    r := p_j = p_z;
    REPORT "EQV: " & boolean'image(r);
    r := p_j /= origin;
    REPORT "NEQ: " & boolean'image(r);
    r := p_j = pair_t'(0.0, 1.0);
    REPORT "AA: " & boolean'image(r);
    r := origin = origin;
    REPORT "CC: " & boolean'image(r);
    r := int_one = int_zero;
    REPORT "INT1: " & boolean'image(r);
    REPORT "RECORD_EQ_DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;
