//! zlib/gzip containers for FST sub-streams, built without a compression
//! crate. Writing: checksums (CRC-32 for gzip, Adler-32 for zlib) plus
//! *stored* deflate blocks — a stored block copies its payload verbatim, so a
//! valid zlib/gzip stream is header + stored blocks + checksum, readable by
//! every inflater. Reading: [`zlib_decompress`]/[`gzip_decompress`] unwrap the
//! container and hand the raw deflate stream to [`super::inflate`].
//!
//! Child module of the FST format core ([`super`]); re-exported from there.

/// CRC-32 (IEEE 802.3, reflected, poly 0xEDB88320) — used by gzip.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Adler-32 — used by zlib.
pub fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn stored_blocks(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 5 * (data.len() / 65535 + 1) + 5);
    let mut chunks = data.chunks(65535).peekable();
    if data.is_empty() {
        // one final empty stored block
        out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
        return out;
    }
    while let Some(c) = chunks.next() {
        let last = chunks.peek().is_none();
        out.push(if last { 1 } else { 0 });
        let len = c.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(c);
    }
    out
}

/// Wrap `data` in a zlib stream using only stored deflate blocks (level 0).
pub fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    out.extend_from_slice(&stored_blocks(data));
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Wrap `data` in a gzip stream using only stored deflate blocks.
pub fn gzip_store(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xFF];
    out.extend_from_slice(&stored_blocks(data));
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

use super::inflate::inflate_raw;

/// Decompress a zlib stream (RFC 1950), verifying the Adler-32 trailer.
pub fn zlib_decompress(d: &[u8]) -> Result<Vec<u8>, String> {
    if d.len() < 6 {
        return Err("zlib: too short".to_string());
    }
    let cmf = d[0];
    let flg = d[1];
    if cmf & 0x0f != 8 {
        return Err("zlib: not deflate".to_string());
    }
    if ((cmf as u16) * 256 + flg as u16) % 31 != 0 {
        return Err("zlib: bad header check".to_string());
    }
    let (out, used) = inflate_raw(&d[2..])?;
    let tail = d
        .get(2 + used..)
        .ok_or_else(|| "zlib: missing adler32".to_string())?;
    if tail.len() < 4 {
        return Err("zlib: missing adler32".to_string());
    }
    let want = u32::from_be_bytes([tail[0], tail[1], tail[2], tail[3]]);
    if adler32(&out) != want {
        return Err("zlib: adler32 mismatch".to_string());
    }
    Ok(out)
}

/// Decompress a gzip stream (RFC 1952), verifying CRC-32 and ISIZE.
pub fn gzip_decompress(d: &[u8]) -> Result<Vec<u8>, String> {
    if d.len() < 18 || d[0] != 0x1F || d[1] != 0x8B || d[2] != 8 {
        return Err("gzip: bad header".to_string());
    }
    let flg = d[3];
    let mut p = 10usize;
    let skip_cstr = |p: &mut usize| -> Result<(), String> {
        while d.get(*p) != Some(&0) {
            *p += 1;
            if *p >= d.len() {
                return Err("gzip: unterminated name/comment".to_string());
            }
        }
        *p += 1;
        Ok(())
    };
    if flg & 0x04 != 0 {
        let xl = u16::from_le_bytes([
            *d.get(p).ok_or("gzip: truncated")?,
            *d.get(p + 1).ok_or("gzip: truncated")?,
        ]) as usize;
        p += 2 + xl;
    }
    if flg & 0x08 != 0 {
        skip_cstr(&mut p)?;
    }
    if flg & 0x10 != 0 {
        skip_cstr(&mut p)?;
    }
    if flg & 0x02 != 0 {
        p += 2;
    }
    if p >= d.len() {
        return Err("gzip: truncated header".to_string());
    }
    let (out, used) = inflate_raw(&d[p..])?;
    let tail = d
        .get(p + used..)
        .ok_or_else(|| "gzip: missing trailer".to_string())?;
    if tail.len() < 8 {
        return Err("gzip: missing trailer".to_string());
    }
    let crc = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
    let isize = u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]);
    if crc32(&out) != crc {
        return Err("gzip: crc32 mismatch".to_string());
    }
    if isize != out.len() as u32 {
        return Err("gzip: isize mismatch".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_known_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn zlib_store_roundtrip() {
        for data in [
            &b""[..],
            b"x",
            b"hdlsim fst test",
            &vec![0xABu8; 200_000][..], // crosses the 65535 stored-block boundary
        ] {
            let z = zlib_store(data);
            assert_eq!(zlib_decompress(&z).unwrap(), data);
        }
    }

    #[test]
    fn gzip_store_roundtrip() {
        for data in [&b""[..], b"hello fst", &vec![7u8; 100_000][..]] {
            let g = gzip_store(data);
            assert_eq!(gzip_decompress(&g).unwrap(), data);
        }
    }

    // Real zlib output (python3 zlib.compress level 6, fixed-Huffman block).
    const FIXED_TEXT: &str =
        "hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 \
    hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 \
    hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 \
    hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 \
    hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 \
    hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 \
    hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 \
    hdlsim FST test vector: the quick brown fox jumps over the lazy dog. 0123456789 ";
    const FIXED_ZLIB: &[u8] = &[
        120, 156, 203, 72, 201, 41, 206, 204, 85, 112, 11, 14, 81, 40, 73, 45, 46, 81, 40, 75, 77,
        46, 201, 47, 178, 82, 40, 201, 72, 85, 40, 44, 205, 76, 206, 86, 72, 42, 202, 47, 207, 83,
        72, 203, 175, 80, 200, 42, 205, 45, 40, 86, 200, 47, 75, 45, 2, 75, 231, 36, 86, 85, 42,
        164, 228, 167, 235, 41, 24, 24, 26, 25, 155, 152, 154, 153, 91, 88, 42, 100, 140, 154, 55,
        106, 30, 9, 230, 1, 0, 5, 40, 215, 121,
    ];

    // Real gzip output (python3 gzip.compress level 6) of the same text.
    const FIXED_GZIP: &[u8] = &[
        31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 203, 72, 201, 41, 206, 204, 85, 112, 11, 14, 81, 40, 73,
        45, 46, 81, 40, 75, 77, 46, 201, 47, 178, 82, 40, 201, 72, 85, 40, 44, 205, 76, 206, 86,
        72, 42, 202, 47, 207, 83, 72, 203, 175, 80, 200, 42, 205, 45, 40, 86, 200, 47, 75, 45, 2,
        75, 231, 36, 86, 85, 42, 164, 228, 167, 235, 41, 24, 24, 26, 25, 155, 152, 154, 153, 91,
        88, 42, 100, 140, 154, 55, 106, 30, 9, 230, 1, 0, 241, 189, 78, 106, 128, 2, 0, 0,
    ];
    // Real zlib output, level 0 (stored blocks).
    const STORED_TEXT: &[u8] = b"stored block test payload 0123456789";
    const STORED_ZLIB: &[u8] = &[
        120, 1, 1, 36, 0, 219, 255, 115, 116, 111, 114, 101, 100, 32, 98, 108, 111, 99, 107, 32,
        116, 101, 115, 116, 32, 112, 97, 121, 108, 111, 97, 100, 32, 48, 49, 50, 51, 52, 53, 54,
        55, 56, 57, 244, 106, 11, 212,
    ];

    #[test]
    fn inflate_fixed_huffman_vector() {
        assert_eq!(zlib_decompress(FIXED_ZLIB).unwrap(), FIXED_TEXT.as_bytes());
        assert_eq!(gzip_decompress(FIXED_GZIP).unwrap(), FIXED_TEXT.as_bytes());
    }

    #[test]
    fn inflate_stored_vector() {
        assert_eq!(zlib_decompress(STORED_ZLIB).unwrap(), STORED_TEXT);
    }

    // Real zlib output (level 9, dynamic-Huffman block) of 800 lowercase letters
    // (python3 random.seed(7), bytes(randrange(97,123) for _ in range(800))).
    const DYN_TEXT: &str = "kemubcrdlsbqgbcnnchcrnbsdhuusbssmbhbrejnerdsjrvfdssugldrwcsbtgpvrnykosoljhzfwyhcsjqpkxojtcdqnfykepnb\
    vcyrszkkwltpszoccipwvcbxwjusvojwmvlaolftdpbgyjexhmmpcfomrienriwnlvmhecfehvhapsfijaenrltskewqtuvxboyv\
    zrmmmmdpumbgcgofdktbdaserdltacgtmeuiltlpddpoppjcedxkxipwfqagqlewrayqjucwiqlflyhrryqkuhtzzygzhmxzhgqp\
    lxaazipigwtlozxllchdhpgkgpttapulzucvdmzwygpfnzukczxmomxcxffeaesozuettpvlerreaazxudqxenggaigjqhyskirn\
    ebxlovsqnqereqqaoyftayzefeptxdrbkvqqrpzydrbhgibydqoraycoktqtqgwioqrzpqhwqirgoendmokcvhncgvjzdyewuvle\
    ieohxdmpfvhfwnqmknglkcxlakroowamkqtjqcdzhdciibyfiyenvimerqspwkcibzwfnciauczicthcidoakrnitebqwhdfibfg\
    jujqygjoqvfilzaibaaxqrgqphodvunvprmqjwghkgwxuemlbeacuxinfbcvmqvjthwjboffioailkrkhbjglfakmcpiqughqyac\
    icemsbmajjuhcsqyevwztmykxpejxtuebwqunxwzqeqyqszavszwvwuhcabeuldmorbuaurvhpiaozcxqrcvqcxxpizcihxyghxu";

    const DYN_ZLIB: &[u8] = &[
        120, 218, 13, 146, 89, 14, 0, 33, 8, 67, 207, 170, 136, 130, 59, 238, 122, 250, 25, 190, 8,
        41, 244, 165, 33, 96, 154, 26, 154, 137, 93, 139, 211, 144, 51, 16, 180, 172, 187, 161, 57,
        187, 238, 61, 105, 210, 13, 125, 198, 102, 186, 111, 203, 154, 222, 167, 139, 166, 109,
        232, 122, 184, 186, 90, 190, 161, 244, 18, 61, 61, 187, 47, 65, 247, 82, 195, 41, 126, 128,
        145, 108, 111, 192, 154, 245, 130, 219, 250, 11, 97, 199, 81, 251, 43, 0, 92, 247, 2, 125,
        182, 159, 125, 21, 191, 211, 138, 170, 68, 59, 76, 213, 238, 122, 60, 148, 82, 5, 91, 82,
        99, 204, 141, 119, 142, 43, 17, 130, 69, 90, 164, 106, 183, 236, 213, 63, 143, 163, 7, 220,
        50, 230, 58, 186, 220, 245, 90, 250, 203, 212, 153, 180, 3, 87, 172, 9, 67, 27, 213, 127,
        236, 56, 20, 184, 145, 112, 114, 28, 177, 26, 83, 75, 173, 30, 208, 156, 112, 126, 14, 43,
        202, 73, 196, 221, 212, 21, 63, 97, 179, 68, 27, 47, 181, 118, 37, 76, 26, 239, 93, 247,
        40, 157, 71, 78, 106, 60, 74, 61, 174, 236, 246, 136, 229, 157, 24, 129, 12, 85, 23, 92,
        29, 67, 213, 25, 223, 132, 101, 210, 219, 215, 85, 155, 223, 12, 240, 78, 42, 233, 192,
        177, 22, 21, 246, 242, 38, 142, 81, 87, 196, 214, 240, 191, 116, 166, 145, 131, 217, 57,
        197, 206, 11, 221, 30, 184, 101, 212, 39, 150, 213, 37, 11, 54, 20, 81, 229, 218, 161, 238,
        67, 139, 117, 28, 211, 116, 88, 34, 173, 190, 251, 183, 228, 88, 95, 35, 229, 71, 135, 18,
        134, 12, 113, 155, 139, 180, 87, 133, 182, 112, 115, 5, 179, 73, 37, 192, 162, 12, 110,
        249, 103, 46, 238, 249, 219, 51, 22, 58, 38, 85, 187, 200, 238, 44, 41, 100, 23, 3, 156,
        168, 66, 43, 101, 171, 20, 100, 120, 1, 243, 200, 0, 255, 22, 150, 47, 230, 197, 9, 155,
        244, 186, 3, 176, 126, 219, 102, 96, 53, 225, 49, 12, 2, 54, 229, 95, 205, 60, 80, 203, 38,
        99, 89, 91, 231, 167, 151, 235, 124, 145, 101, 57, 62, 197, 90, 169, 35, 237, 15, 145, 138,
        89, 51, 175, 218, 146, 248, 237, 40, 184, 125, 38, 166, 168, 81, 193, 60, 156, 173, 134,
        149, 100, 249, 65, 219, 235, 98, 45, 23, 197, 49, 180, 64, 218, 187, 104, 85, 72, 80, 89,
        166, 35, 185, 10, 24, 48, 117, 157, 148, 247, 243, 127, 60, 185, 184, 246, 27, 233, 134,
        83, 209, 159, 49, 81, 111, 153, 249, 236, 39, 40, 87, 250, 83, 171, 191, 189, 246, 175, 85,
        26, 103, 252, 163, 105, 122, 170, 217, 22, 85, 86, 229, 193, 207, 7, 75, 224, 156, 202, 15,
        152, 206, 117, 116, 230, 7, 82, 255, 85, 20,
    ];

    #[test]
    fn inflate_dynamic_huffman_vector() {
        assert_eq!(zlib_decompress(DYN_ZLIB).unwrap(), DYN_TEXT.as_bytes());
    }
}
