PACKAGE BODY pkg2_pkg IS
  FUNCTION "*" (l : cplx; r : cplx) RETURN cplx IS
  BEGIN
    RETURN cplx'(l.re * r.re - l.im * r.im, l.re * r.im + l.im * r.re);
  END FUNCTION;
END PACKAGE BODY pkg2_pkg;
