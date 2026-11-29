//! Full DEFLATE decoder (RFC 1951): bit reader, canonical Huffman tables and
//! block decoders (stored + fixed + dynamic Huffman). Child module of the FST
//! format core; the zlib/gzip containers in [`super`] feed it raw deflate
//! streams and verify their checksums around it.

/// LSB-first bit reader over a byte slice.
struct BitIn<'a> {
    d: &'a [u8],
    pos: usize,
    acc: u32,
    n: u32,
}

impl<'a> BitIn<'a> {
    fn new(d: &'a [u8]) -> Self {
        BitIn {
            d,
            pos: 0,
            acc: 0,
            n: 0,
        }
    }
    fn bit(&mut self) -> Result<u32, String> {
        if self.n == 0 {
            self.acc = *self
                .d
                .get(self.pos)
                .ok_or_else(|| "inflate: unexpected end of stream".to_string())?
                as u32;
            self.pos += 1;
            self.n = 8;
        }
        let b = self.acc & 1;
        self.acc >>= 1;
        self.n -= 1;
        Ok(b)
    }
    /// Read `k` bits, LSB first.
    fn bits(&mut self, k: u32) -> Result<u32, String> {
        let mut v = 0u32;
        for i in 0..k {
            v |= self.bit()? << i;
        }
        Ok(v)
    }
    /// Discard bits up to the next byte boundary.
    fn align(&mut self) {
        self.n = 0;
    }
}

/// Canonical Huffman decoder (puff-style count/symbol decode).
struct Huff {
    count: [u16; 16],
    sym: Vec<u16>,
}

impl Huff {
    fn new(lens: &[u8]) -> Result<Huff, String> {
        let mut count = [0u16; 16];
        for &l in lens {
            if l as usize >= 16 {
                return Err("inflate: code length > 15".to_string());
            }
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 {
            offs[i] = offs[i - 1] + count[i - 1];
        }
        let total = lens.iter().filter(|&&l| l != 0).count();
        let mut sym = vec![0u16; total];
        for (s, &l) in lens.iter().enumerate() {
            if l != 0 {
                sym[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Huff { count, sym })
    }

    fn decode(&self, b: &mut BitIn) -> Result<u16, String> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= b.bit()? as i32;
            let c = self.count[len] as i32;
            if code < first + c {
                let i = index + (code - first);
                return self
                    .sym
                    .get(i as usize)
                    .copied()
                    .ok_or_else(|| "inflate: bad huffman code".to_string());
            }
            index += c;
            first = (first + c) << 1;
            code <<= 1;
        }
        Err("inflate: huffman code too long".to_string())
    }
}

const LEN_BASE: [u32; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u32; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn fixed_tables() -> Result<(Huff, Huff), String> {
    let mut ll = [0u8; 288];
    for (i, l) in ll.iter_mut().enumerate() {
        *l = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let lit = Huff::new(&ll)?;
    let dist = Huff::new(&[5u8; 32])?;
    Ok((lit, dist))
}

/// Decode the hlit+hdist code lengths, expanding the repeat symbols
/// (16 = repeat previous length, 17/18 = runs of zeros).
fn decode_code_lengths(b: &mut BitIn, cl: &Huff, total: usize) -> Result<Vec<u8>, String> {
    let mut lens = vec![0u8; total];
    let mut i = 0;
    while i < total {
        let s = cl.decode(b)?;
        match s {
            0..=15 => {
                lens[i] = s as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err("inflate: repeat with no previous".to_string());
                }
                let rep = 3 + b.bits(2)? as usize;
                if i + rep > total {
                    return Err("inflate: repeat overflow".to_string());
                }
                let prev = lens[i - 1];
                for _ in 0..rep {
                    lens[i] = prev;
                    i += 1;
                }
            }
            17 => {
                let rep = 3 + b.bits(3)? as usize;
                if i + rep > total {
                    return Err("inflate: repeat overflow".to_string());
                }
                i += rep;
            }
            18 => {
                let rep = 11 + b.bits(7)? as usize;
                if i + rep > total {
                    return Err("inflate: repeat overflow".to_string());
                }
                i += rep;
            }
            _ => return Err("inflate: bad code-length symbol".to_string()),
        }
    }
    Ok(lens)
}

fn dynamic_tables(b: &mut BitIn) -> Result<(Huff, Huff), String> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = b.bits(5)? as usize + 257;
    let hdist = b.bits(5)? as usize + 1;
    let hclen = b.bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("inflate: too many codes".to_string());
    }
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[ORDER[i]] = b.bits(3)? as u8;
    }
    let cl = Huff::new(&cl_lens)?;
    let lens = decode_code_lengths(b, &cl, hlit + hdist)?;
    if lens[256] == 0 {
        return Err("inflate: missing end-of-block code".to_string());
    }
    Ok((Huff::new(&lens[..hlit])?, Huff::new(&lens[hlit..])?))
}

fn inflate_block(b: &mut BitIn, out: &mut Vec<u8>, lit: &Huff, dist: &Huff) -> Result<(), String> {
    loop {
        let s = lit.decode(b)? as usize;
        if s < 256 {
            out.push(s as u8);
        } else if s == 256 {
            return Ok(());
        } else {
            let li = s - 257;
            if li >= 29 {
                return Err("inflate: bad length symbol".to_string());
            }
            let len = LEN_BASE[li] + b.bits(LEN_EXTRA[li])?;
            let ds = dist.decode(b)? as usize;
            if ds >= 30 {
                return Err("inflate: bad distance symbol".to_string());
            }
            let dd = (DIST_BASE[ds] + b.bits(DIST_EXTRA[ds])?) as usize;
            if dd > out.len() {
                return Err("inflate: distance too far back".to_string());
            }
            let start = out.len() - dd;
            for k in 0..len as usize {
                let v = out[start + k];
                out.push(v);
            }
        }
    }
}

/// Raw DEFLATE decompression. Returns the output and the number of input bytes
/// consumed (the checksum, if any, starts at that offset).
pub fn inflate_raw(d: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let mut b = BitIn::new(d);
    let mut out = Vec::new();
    loop {
        let bfinal = b.bit()?;
        let btype = b.bits(2)?;
        match btype {
            0 => {
                b.align();
                let hdr =
                    b.d.get(b.pos..b.pos + 4)
                        .ok_or_else(|| "inflate: truncated stored block".to_string())?;
                let len = u16::from_le_bytes([hdr[0], hdr[1]]) as usize;
                let nlen = u16::from_le_bytes([hdr[2], hdr[3]]);
                if nlen != !(len as u16) {
                    return Err("inflate: stored block LEN/NLEN mismatch".to_string());
                }
                let data =
                    b.d.get(b.pos + 4..b.pos + 4 + len)
                        .ok_or_else(|| "inflate: truncated stored block".to_string())?;
                out.extend_from_slice(data);
                b.pos += 4 + len;
            }
            1 => {
                let (lit, dist) = fixed_tables()?;
                inflate_block(&mut b, &mut out, &lit, &dist)?;
            }
            2 => {
                let (lit, dist) = dynamic_tables(&mut b)?;
                inflate_block(&mut b, &mut out, &lit, &dist)?;
            }
            _ => return Err("inflate: reserved block type".to_string()),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok((out, b.pos))
}
