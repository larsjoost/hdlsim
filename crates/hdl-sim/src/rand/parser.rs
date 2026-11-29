//! `$rand_solve` spec parser: `;`-separated clauses, each either a domain
//! (`name: lo..hi` or `name: v1, v2, ...`) or a constraint expression over
//! the declared variables. Produces the types in `constraint.rs`.
//! Pure move from `rand.rs`.

use super::constraint::{CBinOp, CUnOp};
use super::{CExpr, Domain, Spec};

/// Parse a `$rand_solve` spec: `;`-separated clauses, each either a domain
/// (`name: lo..hi` or `name: v1, v2, ...`) or a constraint expression over the
/// declared variables.
pub fn parse_spec(text: &str) -> Result<Spec, String> {
    let mut p = Parser {
        b: text.as_bytes(),
        pos: 0,
    };
    let mut spec = Spec::default();
    loop {
        p.skip_ws();
        if p.eof() {
            break;
        }
        let save = p.pos;
        if let Some(name) = p.try_ident() {
            p.skip_ws();
            if p.peek() == Some(b':') {
                p.bump();
                let dom = p.parse_domain()?;
                if spec.domains.iter().any(|(n, _)| *n == name) {
                    return Err(format!("duplicate variable '{}'", name));
                }
                spec.domains.push((name, dom));
            } else {
                p.pos = save;
                spec.constraints.push(p.parse_or()?);
            }
        } else {
            spec.constraints.push(p.parse_or()?);
        }
        p.skip_ws();
        if p.peek() == Some(b';') {
            p.bump();
        } else if !p.eof() {
            return Err(format!("expected ';' at byte {}", p.pos));
        }
    }
    Ok(spec)
}

struct Parser<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn eof(&self) -> bool {
        self.pos >= self.b.len()
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<u8> {
        self.b.get(self.pos + 1).copied()
    }

    fn bump(&mut self) {
        self.pos += 1;
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.bump();
        }
    }

    fn try_ident(&mut self) -> Option<String> {
        let start = self.pos;
        if !matches!(self.peek(), Some(c) if c.is_ascii_alphabetic() || c == b'_') {
            return None;
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
            self.bump();
        }
        Some(String::from_utf8_lossy(&self.b[start..self.pos]).into_owned())
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.bump();
        }
        if start == self.pos {
            return Err(format!("expected integer at byte {}", self.pos));
        }
        let s = std::str::from_utf8(&self.b[start..self.pos])
            .map_err(|_| format!("invalid integer at byte {}", start))?;
        s.parse::<i64>()
            .map_err(|_| format!("integer literal out of range at byte {}", start))
    }

    /// Domain body: `lo..hi` or `v1, v2, ...`.
    fn parse_domain(&mut self) -> Result<Domain, String> {
        self.skip_ws();
        let first = self.parse_int()?;
        self.skip_ws();
        if self.peek() == Some(b'.') && self.peek2() == Some(b'.') {
            self.bump();
            self.bump();
            self.skip_ws();
            let hi = self.parse_int()?;
            Ok(Domain::Range(first, hi))
        } else {
            let mut set = vec![first];
            loop {
                self.skip_ws();
                if self.peek() == Some(b',') {
                    self.bump();
                    self.skip_ws();
                    set.push(self.parse_int()?);
                } else {
                    break;
                }
            }
            Ok(Domain::Set(set))
        }
    }

    fn parse_or(&mut self) -> Result<CExpr, String> {
        let mut l = self.parse_and()?;
        loop {
            self.skip_ws();
            if self.peek() == Some(b'|') && self.peek2() == Some(b'|') {
                self.bump();
                self.bump();
                let r = self.parse_and()?;
                l = CExpr::Bin {
                    op: CBinOp::Or,
                    l: Box::new(l),
                    r: Box::new(r),
                };
            } else {
                return Ok(l);
            }
        }
    }

    fn parse_and(&mut self) -> Result<CExpr, String> {
        let mut l = self.parse_cmp()?;
        loop {
            self.skip_ws();
            if self.peek() == Some(b'&') && self.peek2() == Some(b'&') {
                self.bump();
                self.bump();
                let r = self.parse_cmp()?;
                l = CExpr::Bin {
                    op: CBinOp::And,
                    l: Box::new(l),
                    r: Box::new(r),
                };
            } else {
                return Ok(l);
            }
        }
    }

    fn parse_cmp(&mut self) -> Result<CExpr, String> {
        let l = self.parse_add()?;
        self.skip_ws();
        let op = match (self.peek(), self.peek2()) {
            (Some(b'='), Some(b'=')) => Some(CBinOp::Eq),
            (Some(b'!'), Some(b'=')) => Some(CBinOp::Ne),
            (Some(b'<'), Some(b'=')) => Some(CBinOp::Le),
            (Some(b'>'), Some(b'=')) => Some(CBinOp::Ge),
            (Some(b'<'), _) => Some(CBinOp::Lt),
            (Some(b'>'), _) => Some(CBinOp::Gt),
            _ => None,
        };
        match op {
            Some(op) => {
                self.bump();
                if matches!(op, CBinOp::Eq | CBinOp::Ne | CBinOp::Le | CBinOp::Ge) {
                    self.bump();
                }
                let r = self.parse_add()?;
                Ok(CExpr::Bin {
                    op,
                    l: Box::new(l),
                    r: Box::new(r),
                })
            }
            None => Ok(l),
        }
    }

    fn parse_add(&mut self) -> Result<CExpr, String> {
        let mut l = self.parse_mul()?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some(b'+') => CBinOp::Add,
                Some(b'-') => CBinOp::Sub,
                _ => return Ok(l),
            };
            self.bump();
            let r = self.parse_mul()?;
            l = CExpr::Bin {
                op,
                l: Box::new(l),
                r: Box::new(r),
            };
        }
    }

    fn parse_mul(&mut self) -> Result<CExpr, String> {
        let mut l = self.parse_unary()?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some(b'*') => CBinOp::Mul,
                Some(b'/') => CBinOp::Div,
                Some(b'%') => CBinOp::Rem,
                _ => return Ok(l),
            };
            self.bump();
            let r = self.parse_unary()?;
            l = CExpr::Bin {
                op,
                l: Box::new(l),
                r: Box::new(r),
            };
        }
    }

    fn parse_unary(&mut self) -> Result<CExpr, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'-') => {
                self.bump();
                let e = self.parse_unary()?;
                Ok(CExpr::Un {
                    op: CUnOp::Neg,
                    e: Box::new(e),
                })
            }
            Some(b'!') => {
                self.bump();
                let e = self.parse_unary()?;
                Ok(CExpr::Un {
                    op: CUnOp::Not,
                    e: Box::new(e),
                })
            }
            _ => self.parse_prim(),
        }
    }

    fn parse_prim(&mut self) -> Result<CExpr, String> {
        self.skip_ws();
        match self.peek() {
            Some(c) if c.is_ascii_digit() => Ok(CExpr::Int(self.parse_int()?)),
            Some(b'(') => {
                self.bump();
                let e = self.parse_or()?;
                self.skip_ws();
                if self.peek() == Some(b')') {
                    self.bump();
                    Ok(e)
                } else {
                    Err(format!("expected ')' at byte {}", self.pos))
                }
            }
            _ => match self.try_ident() {
                Some(name) => Ok(CExpr::Var(name)),
                None => Err(format!("expected expression at byte {}", self.pos)),
            },
        }
    }
}
