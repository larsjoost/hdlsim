//! Integer expression evaluator behind the Tcl `expr` command and the
//! `if`/`while` conditions: a small recursive-descent parser over the
//! already-substituted text. Numbers are decimal or `0x` hex `i64`;
//! `&&`/`||` yield 0/1; overflow and division/modulo by zero are errors,
//! never panics.

/// Integer expression evaluator (after `$` substitution): precedence
/// `||` < `&&` < `==`/`!=` < `<`/`<=`/`>`/`>=` < `+`/`-` < `*`/`/`/`%` < unary.
pub fn eval_expr(text: &str) -> Result<i64, String> {
    let mut p = ExprParser {
        b: text.as_bytes(),
        pos: 0,
    };
    let v = p.or()?;
    p.ws();
    if p.pos != p.b.len() {
        return Err(format!("expr: trailing '{}'", &text[p.pos..]));
    }
    Ok(v)
}

struct ExprParser<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> ExprParser<'a> {
    fn ws(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t') {
            self.pos += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }
    fn eat2(&mut self, s: &[u8]) -> bool {
        if self.b[self.pos..].starts_with(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }
    fn or(&mut self) -> Result<i64, String> {
        let mut v = self.and()?;
        loop {
            self.ws();
            if self.eat2(b"||") {
                let r = self.and()?;
                v = ((v != 0) || (r != 0)) as i64;
            } else {
                return Ok(v);
            }
        }
    }
    fn and(&mut self) -> Result<i64, String> {
        let mut v = self.eq()?;
        loop {
            self.ws();
            if self.eat2(b"&&") {
                let r = self.eq()?;
                v = ((v != 0) && (r != 0)) as i64;
            } else {
                return Ok(v);
            }
        }
    }
    fn eq(&mut self) -> Result<i64, String> {
        let mut v = self.rel()?;
        loop {
            self.ws();
            if self.eat2(b"==") {
                let r = self.rel()?;
                v = (v == r) as i64;
            } else if self.eat2(b"!=") {
                let r = self.rel()?;
                v = (v != r) as i64;
            } else {
                return Ok(v);
            }
        }
    }
    fn rel(&mut self) -> Result<i64, String> {
        let mut v = self.add()?;
        loop {
            self.ws();
            if self.eat2(b"<=") {
                let r = self.add()?;
                v = (v <= r) as i64;
            } else if self.eat2(b">=") {
                let r = self.add()?;
                v = (v >= r) as i64;
            } else if self.peek() == Some(b'<') {
                self.pos += 1;
                let r = self.add()?;
                v = (v < r) as i64;
            } else if self.peek() == Some(b'>') {
                self.pos += 1;
                let r = self.add()?;
                v = (v > r) as i64;
            } else {
                return Ok(v);
            }
        }
    }
    fn add(&mut self) -> Result<i64, String> {
        let mut v = self.mul()?;
        loop {
            self.ws();
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    v += self.mul()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    v -= self.mul()?;
                }
                _ => return Ok(v),
            }
        }
    }
    fn mul(&mut self) -> Result<i64, String> {
        let mut v = self.unary()?;
        loop {
            self.ws();
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    v = v.checked_mul(self.unary()?).ok_or("expr: overflow")?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let r = self.unary()?;
                    if r == 0 {
                        return Err("expr: division by zero".to_string());
                    }
                    v = v.checked_div(r).ok_or("expr: overflow")?;
                }
                Some(b'%') => {
                    self.pos += 1;
                    let r = self.unary()?;
                    if r == 0 {
                        return Err("expr: modulo by zero".to_string());
                    }
                    v = v.checked_rem(r).ok_or("expr: overflow")?;
                }
                _ => return Ok(v),
            }
        }
    }
    fn unary(&mut self) -> Result<i64, String> {
        self.ws();
        match self.peek() {
            Some(b'!') => {
                self.pos += 1;
                Ok((self.unary()? == 0) as i64)
            }
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.unary()
            }
            _ => self.primary(),
        }
    }
    fn primary(&mut self) -> Result<i64, String> {
        self.ws();
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let v = self.or()?;
                self.ws();
                if self.peek() == Some(b')') {
                    self.pos += 1;
                    Ok(v)
                } else {
                    Err("expr: missing )".to_string())
                }
            }
            Some(c) if c.is_ascii_digit() => {
                let start = self.pos;
                if self.b[self.pos..].starts_with(b"0x") || self.b[self.pos..].starts_with(b"0X") {
                    self.pos += 2;
                    while self.pos < self.b.len() && self.b[self.pos].is_ascii_hexdigit() {
                        self.pos += 1;
                    }
                    i64::from_str_radix(&String::from_utf8_lossy(&self.b[start + 2..self.pos]), 16)
                        .map_err(|_| "expr: bad hex".to_string())
                } else {
                    while self.pos < self.b.len() && self.b[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    String::from_utf8_lossy(&self.b[start..self.pos])
                        .parse()
                        .map_err(|_| "expr: bad number".to_string())
                }
            }
            _ => Err(format!("expr: unexpected '{}'", self.pos)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expr_precedence_and_logic() {
        assert_eq!(eval_expr("1 + 2 * 3").unwrap(), 7);
        assert_eq!(eval_expr("(1 + 2) * 3").unwrap(), 9);
        assert_eq!(eval_expr("1 < 2 && 3 >= 3").unwrap(), 1);
        assert_eq!(eval_expr("!(1 == 2) || 0").unwrap(), 1);
        assert_eq!(eval_expr("0x10 + 2").unwrap(), 18);
        assert_eq!(eval_expr("7 % 3").unwrap(), 1);
        assert!(eval_expr("1 / 0").is_err());
    }
}
