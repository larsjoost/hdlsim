//! Checkpoint wire primitives: the little-endian byte writer ([`W`]) and
//! reader ([`R`]) every codec section builds on. `R` is bounds- and
//! overflow-checked; every read is a `Result`, so a truncated or corrupt
//! checkpoint fails loudly instead of panicking. Pure move from `ckpt.rs`.

use hdl_ir::value::Value;

pub(super) struct W<'a> {
    pub(super) buf: &'a mut Vec<u8>,
}
impl<'a> W<'a> {
    pub(super) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub(super) fn bool(&mut self, v: bool) {
        self.u8(v as u8);
    }
    pub(super) fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(super) fn usize(&mut self, v: usize) {
        self.u64(v as u64);
    }
    pub(super) fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
    }
    pub(super) fn value(&mut self, v: &Value) {
        self.u32(v.bits().len() as u32);
        self.buf.extend_from_slice(v.bits());
    }
}

pub(super) struct R<'a> {
    pub(super) buf: &'a [u8],
    pub(super) pos: usize,
}
impl<'a> R<'a> {
    pub(super) fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self
            .buf
            .get(self.pos..self.pos.checked_add(n).ok_or("overflow")?)
            .ok_or("truncated checkpoint")?;
        self.pos += n;
        Ok(s)
    }
    pub(super) fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn bool(&mut self) -> Result<bool, String> {
        Ok(self.u8()? != 0)
    }
    pub(super) fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| "bad u32")?,
        ))
    }
    pub(super) fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| "bad u64")?,
        ))
    }
    pub(super) fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| "bad i64")?,
        ))
    }
    pub(super) fn usize(&mut self) -> Result<usize, String> {
        Ok(self.u64()? as usize)
    }
    pub(super) fn str(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| "bad utf8".to_string())
    }
    pub(super) fn value(&mut self) -> Result<Value, String> {
        let n = self.u32()? as usize;
        if n > (1 << 24) {
            return Err("value too large".to_string());
        }
        Ok(Value {
            bits: self.take(n)?.to_vec(),
            real: false,
        })
    }
}
