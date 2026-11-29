//! FST block assembly — the serialized sections of an `.fst` file image:
//! the value-change block (records region + position table + time table),
//! the geometry block, the gzip'd hierarchy block and the fixed 329-byte
//! header. [`build_blocks`] assembles them around a record-encoding input.
//!
//! Child module of the FST sink ([`super`]).

use super::layout::Layout;
use crate::fst::{gzip_store, put_cstr, put_u64be, put_varint, zlib_store};
use hdl_ir::elab::Flat;

const WRITER_STR: &str = concat!("hdlsim ", env!("CARGO_PKG_VERSION"));
const TIMESCALE_FS: i8 = -15;

/// The records region of the VC block: per non-empty chain a `wrlen = 0`
/// marker plus the record bytes, and the matching position (chain) table.
fn push_records(vc: &mut Vec<u8>, pos_table: &mut Vec<u8>, rec_bytes: &[Vec<u8>]) {
    let mut fpos = 1u64; // record positions are 1-based relative to packtype
    let mut prevpos = 0u64;
    let mut zerocnt = 0u64;
    for rb in rec_bytes {
        if rb.is_empty() {
            zerocnt += 1;
            continue;
        }
        if zerocnt > 0 {
            put_varint(pos_table, zerocnt << 1);
            zerocnt = 0;
        }
        let pos = fpos;
        put_varint(pos_table, ((pos - prevpos) << 1) | 1);
        prevpos = pos;
        put_varint(vc, 0); // wrlen = 0: uncompressed records follow
        vc.extend_from_slice(rb);
        fpos += 1 + rb.len() as u64;
    }
    if zerocnt > 0 {
        put_varint(pos_table, zerocnt << 1);
    }
}

/// The value-change block: header, zlib'd bits array, per-handle record
/// chains, position table and time table.
pub(super) fn build_vc_block(
    n: usize,
    start: u64,
    end: u64,
    bits: &[u8],
    rec_bytes: &[Vec<u8>],
    times: &[u64],
) -> Vec<u8> {
    let mut vc: Vec<u8> = Vec::new();
    put_u64be(&mut vc, start);
    put_u64be(&mut vc, end);
    let memreq: u64 = rec_bytes.iter().map(|r| r.len() as u64 + 1).sum();
    put_u64be(&mut vc, memreq);
    let bits_z = zlib_store(bits);
    put_varint(&mut vc, bits.len() as u64);
    put_varint(&mut vc, bits_z.len() as u64);
    put_varint(&mut vc, n as u64);
    vc.extend_from_slice(&bits_z);
    put_varint(&mut vc, n as u64); // waves count
    vc.push(b'Z'); // packtype: zlib
    let mut pos_table: Vec<u8> = Vec::new();
    push_records(&mut vc, &mut pos_table, rec_bytes);
    // Time table: absolute first time, then deltas.
    let mut tt: Vec<u8> = Vec::new();
    put_varint(&mut tt, times[0]);
    for w in times.windows(2) {
        put_varint(&mut tt, w[1] - w[0]);
    }
    let tt_z = zlib_store(&tt);
    vc.extend_from_slice(&pos_table);
    put_u64be(&mut vc, pos_table.len() as u64);
    vc.extend_from_slice(&tt_z);
    put_u64be(&mut vc, tt.len() as u64);
    put_u64be(&mut vc, tt_z.len() as u64);
    put_u64be(&mut vc, times.len() as u64);

    let mut vc_block = vec![1u8];
    put_u64be(&mut vc_block, (8 + vc.len()) as u64);
    vc_block.extend_from_slice(&vc);
    vc_block
}

/// The geometry block: per-handle width varints (reals as zero width).
pub(super) fn build_geom_block(n: usize, lay: &Layout) -> Vec<u8> {
    let mut geom_data: Vec<u8> = Vec::new();
    for h in 0..n {
        // geom encodes reals as a zero-width varint
        put_varint(
            &mut geom_data,
            if lay.reals[h] {
                0
            } else {
                lay.widths[h] as u64
            },
        );
    }
    let geom_z = zlib_store(&geom_data);
    let mut geom_block = vec![3u8];
    put_u64be(&mut geom_block, (24 + geom_z.len()) as u64);
    put_u64be(&mut geom_block, geom_data.len() as u64);
    put_u64be(&mut geom_block, n as u64);
    geom_block.extend_from_slice(&geom_z);
    geom_block
}

/// Hierarchy-emit threading: flat + the per-node tables the enclosing
/// writer built; a params struct would just relocate the same fields.
#[allow(clippy::too_many_arguments)]
fn emit_hier(
    id: usize,
    flat: &Flat,
    children: &Vec<Vec<usize>>,
    scope_path: &Vec<String>,
    order: &[usize],
    handle_of: &[usize],
    widths: &[usize],
    hier: &mut Vec<u8>,
    count: &mut usize,
) {
    hier.push(254); // FST_ST_VCD_SCOPE
    hier.push(0); // module
    put_cstr(hier, &flat.scopes[id].name);
    put_cstr(hier, &scope_path[id]);
    *count += 1;
    for &si in order {
        if flat.signals[si].scope as usize != id {
            continue;
        }
        let h = handle_of[si];
        let sig = &flat.signals[si];
        let path = &scope_path[id];
        let local = if path.is_empty() {
            sig.name.as_str()
        } else {
            sig.name
                .strip_prefix(&format!("{}.", path))
                .unwrap_or(&sig.name)
        };
        let (vt, vd, len) = match sig.kind {
            // FST_VT_VCD_REAL: 8 raw f64 bytes, geom width 0
            hdl_ir::SigKind::Real => (3u8, 0u8, 8u64),
            hdl_ir::SigKind::Reg => (5u8, 0u8, widths[h] as u64), // FST_VT_VCD_REG
            hdl_ir::SigKind::Input => (16, 1, widths[h] as u64),
            hdl_ir::SigKind::Output => (16, 2, widths[h] as u64),
            hdl_ir::SigKind::Inout => (16, 3, widths[h] as u64),
            _ => (16, 0, widths[h] as u64), // FST_VT_VCD_WIRE
        };
        hier.push(vt);
        hier.push(vd);
        put_cstr(hier, local);
        put_varint(hier, len);
        put_varint(hier, 0); // no alias: new handle (implicitly h+1 by order)
    }
    for &ch in &children[id] {
        emit_hier(
            ch, flat, children, scope_path, order, handle_of, widths, hier, count,
        );
    }
    hier.push(255); // upscope
}

/// The hierarchy block (gzip'd scope/var walk); returns the block and the
/// number of scopes emitted (the header's scope count).
pub(super) fn build_hier_block(flat: &Flat, lay: &Layout) -> (Vec<u8>, usize) {
    let children = super::layout::child_scopes(flat);
    let scope_path = super::layout::scope_paths(&flat.scopes);
    let mut hier: Vec<u8> = Vec::new();
    let mut hier_scopes = 0usize;
    if !flat.scopes.is_empty() {
        emit_hier(
            flat.top_scope as usize,
            flat,
            &children,
            &scope_path,
            &lay.order,
            &lay.handle_of,
            &lay.widths,
            &mut hier,
            &mut hier_scopes,
        );
    }
    let hier_z = gzip_store(&hier);
    let mut hier_block = vec![4u8];
    put_u64be(&mut hier_block, (16 + hier_z.len()) as u64);
    put_u64be(&mut hier_block, hier.len() as u64);
    hier_block.extend_from_slice(&hier_z);
    (hier_block, hier_scopes)
}

/// The header block: fixed 329-byte section with timescale, writer string
/// and the scope/var/handle counts.
pub(super) fn build_header(n: usize, start: u64, end: u64, hier_scopes: usize) -> Vec<u8> {
    let mut hdr: Vec<u8> = Vec::with_capacity(330);
    hdr.push(0); // FST_BL_HDR
    put_u64be(&mut hdr, 329);
    put_u64be(&mut hdr, start);
    put_u64be(&mut hdr, end);
    // The FST spec's endian test word is exactly the bytes of e.
    hdr.extend_from_slice(&std::f64::consts::E.to_le_bytes());
    put_u64be(&mut hdr, 0); // memory used by writer
    put_u64be(&mut hdr, hier_scopes as u64);
    put_u64be(&mut hdr, n as u64); // hier var entries
    put_u64be(&mut hdr, n as u64); // max handle
    put_u64be(&mut hdr, 1); // VC sections
    hdr.push(TIMESCALE_FS as u8);
    let mut ver = [0u8; 128];
    ver[..WRITER_STR.len()].copy_from_slice(WRITER_STR.as_bytes());
    hdr.extend_from_slice(&ver);
    let mut date = [0u8; 119];
    date[..6].copy_from_slice(b"hdlsim");
    hdr.extend_from_slice(&date);
    hdr.push(0); // filetype: VCD
    put_u64be(&mut hdr, 0); // timezero
    debug_assert_eq!(hdr.len(), 330);
    hdr
}
