//! FST (Fast Signal Trace) wave format — the native binary wave format of
//! GTKWave, readable by `hdlsim wave file.fst -o out.html` and every GTKWave
//! build. This module is the format core: the shared byte primitives (LEB128
//! varints, big-endian u64s, NUL-terminated strings) and the child modules —
//! [`compress`] (zlib/gzip containers), [`inflate`] (DEFLATE decoder) and
//! [`reader`] ([`read_fst`], which parses an `.fst` file into a [`Flat`] +
//! event list). The writer sink lives in `sinks/fst.rs`.
//!
//! Format summary (verified against GTKWave's `fstapi.c`): a file is a
//! sequence of blocks, each `u8 tag + u64be length` where the length includes
//! the 8 length bytes but not the tag. Blocks: header (tag 0, length 329),
//! value-change data (tag 1), blackout (2), geometry (3), hierarchy (4, gzip),
//! skip (255). Multi-byte integers are big-endian, variable-length integers are
//! LEB128 varints, strings are NUL-terminated. Value changes are grouped in one
//! VC block per time section; within it, a bits array (initial values), one
//! record chain per variable, a position (chain) table and a time table.

// ---- byte-level writers (shared with the sink) --------------------------------

/// Append an unsigned LEB128 varint.
pub(crate) fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// Append a big-endian u64.
pub(crate) fn put_u64be(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// Append a NUL-terminated string.
pub(crate) fn put_cstr(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

// ---- child modules (re-exported so the `fst::` paths are unchanged) ------------

mod compress;
mod inflate;
mod reader;

pub use compress::{adler32, crc32, gzip_decompress, gzip_store, zlib_decompress, zlib_store};
pub use inflate::inflate_raw;
pub use reader::read_fst;
