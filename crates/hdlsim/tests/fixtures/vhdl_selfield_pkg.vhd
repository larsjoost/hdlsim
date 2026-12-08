-- Second regression layer: a record-typed formal's field select must
-- carry the FIELD's type mark when dispatching a call from another
-- function's body. Walking the mark through to the record root made
-- `f(rec.field)` match the record-typed overload again at every nesting
-- level — mutual recursion between same-arity overloads.
package selfield_pkg is
  subtype vec_t is std_ulogic_vector(7 downto 0);

  type rec_t is record
    a : vec_t;
    b : vec_t;
  end record;

  function f (data : rec_t) return integer;
  function f (data : vec_t) return integer;
  function wrap (data : rec_t) return integer;
end package;
