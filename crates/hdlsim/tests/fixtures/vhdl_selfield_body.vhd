-- The body of selfield_pkg: two same-arity `f` overloads (record vs
-- vector) and a wrapper whose body dispatches on a FIELD of its own
-- formal — the shape that recursed when the field's mark was lost.
package body selfield_pkg is
  function f (data : rec_t) return integer is
  begin
    return f(data.a);
  end function;

  function f (data : vec_t) return integer is
    variable n : integer := 0;
  begin
    for i in data'range loop
      if data(i) = '1' then
        n := n + 1;
      end if;
    end loop;
    return n;
  end function;

  function wrap (data : rec_t) return integer is
  begin
    return f(data.a);
  end function;
end package body;
