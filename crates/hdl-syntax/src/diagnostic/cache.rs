//! Binary diagnostic codec for the persistent parse cache: little-endian,
//! length-prefixed, spans stored as byte offsets (the `FileId` is re-attached
//! on decode).

use super::{codes::intern_code, Diagnostic, Severity};

impl Diagnostic {
    /// Binary encoding of one diagnostic (spans stored as offsets; the `FileId`
    /// is re-attached by [`decode_diags`]).
    fn encode(&self, out: &mut Vec<u8>) {
        out.push(match self.severity {
            Severity::Error => 0,
            Severity::Warning => 1,
            Severity::Note => 2,
        });
        w_str(out, self.code);
        match self.span {
            Some(s) => {
                out.push(1);
                out.extend_from_slice(&s.start.to_le_bytes());
                out.extend_from_slice(&s.end.to_le_bytes());
            }
            None => out.push(0),
        }
        w_str(out, &self.message);
        match &self.help {
            Some(h) => {
                out.push(1);
                w_str(out, h);
            }
            None => out.push(0),
        }
    }
}

fn w_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

/// Serialize a diagnostic list (little-endian, length-prefixed).
pub fn encode_diags(ds: &[Diagnostic]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(ds.len() as u32).to_le_bytes());
    for d in ds {
        d.encode(&mut out);
    }
    out
}

struct R<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.buf.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn str(&mut self) -> Option<&'a str> {
        let n = self.u32()? as usize;
        std::str::from_utf8(self.take(n)?).ok()
    }
}

/// Decode [`encode_diags`] output, re-attaching `file` to every span.
pub fn decode_diags(file: crate::source::FileId, bytes: &[u8]) -> Option<Vec<Diagnostic>> {
    let mut r = R { buf: bytes, pos: 0 };
    let n = r.u32()? as usize;
    if n > (1 << 20) {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(decode_one(&mut r, file)?);
    }
    if r.pos != bytes.len() {
        return None;
    }
    Some(out)
}

/// Decode one diagnostic; `None` on any malformed field.
fn decode_one(r: &mut R, file: crate::source::FileId) -> Option<Diagnostic> {
    let severity = match r.u8()? {
        0 => Severity::Error,
        1 => Severity::Warning,
        2 => Severity::Note,
        _ => return None,
    };
    let code = intern_code(r.str()?);
    let span = match r.u8()? {
        0 => None,
        1 => Some(crate::source::Span::new(file, r.u32()?, r.u32()?)),
        _ => return None,
    };
    let message = r.str()?.to_string();
    let help = match r.u8()? {
        0 => None,
        1 => Some(r.str()?.to_string()),
        _ => return None,
    };
    Some(Diagnostic {
        code,
        severity,
        span,
        message,
        help,
    })
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    use crate::source::{FileId, Span};

    #[test]
    fn diags_encode_decode_roundtrip() {
        let ds = vec![
            Diagnostic::error("E0301", Some(Span::new(FileId(0), 3, 9)), "expected `;`")
                .with_help("add it"),
            Diagnostic::warning("W0001", None, "file-level warning"),
            Diagnostic {
                code: "E9999", // unknown code collapses to E0000, no panic/leak
                severity: Severity::Note,
                span: None,
                message: "note".into(),
                help: None,
            },
        ];
        let bytes = encode_diags(&ds);
        let back = decode_diags(FileId(0), &bytes).unwrap();
        assert_eq!(back.len(), 3);
        assert_eq!(back[0].code, "E0301");
        assert_eq!(back[0].severity, Severity::Error);
        assert_eq!(back[0].span, Some(Span::new(FileId(0), 3, 9)));
        assert_eq!(back[0].message, "expected `;`");
        assert_eq!(back[0].help.as_deref(), Some("add it"));
        assert_eq!(back[1].span, None);
        assert_eq!(back[2].code, "E0000");
        assert!(decode_diags(FileId(0), &bytes[..3]).is_none());
    }
}
