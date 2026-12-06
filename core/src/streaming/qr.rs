//! Pure-Rust ISO/IEC 18004 QR Code encoder (Byte mode, ECC Level L, Versions 1..=6)
//! producing self-contained `data:image/svg+xml;base64,...` images with zero external crates.

use base64::Engine as _;

struct VersionSpec {
    version: usize,
    size: usize,
    data_codewords: usize,
    ecc_codewords: usize,
    alignment_centers: &'static [usize],
}

// Versions 1..=6, Error Correction Level L (single RS block for v1..=5, 2 blocks for v6 -> we cover v1..=5 single-block up to 106 bytes and v6 2-block up to 134 bytes).
const VERSION_SPECS: &[VersionSpec] = &[
    VersionSpec {
        version: 1,
        size: 21,
        data_codewords: 19,
        ecc_codewords: 7,
        alignment_centers: &[],
    },
    VersionSpec {
        version: 2,
        size: 25,
        data_codewords: 34,
        ecc_codewords: 10,
        alignment_centers: &[6, 18],
    },
    VersionSpec {
        version: 3,
        size: 29,
        data_codewords: 55,
        ecc_codewords: 15,
        alignment_centers: &[6, 22],
    },
    VersionSpec {
        version: 4,
        size: 33,
        data_codewords: 80,
        ecc_codewords: 20,
        alignment_centers: &[6, 26],
    },
    VersionSpec {
        version: 5,
        size: 37,
        data_codewords: 108,
        ecc_codewords: 26,
        alignment_centers: &[6, 30],
    },
    VersionSpec {
        version: 6,
        size: 41,
        data_codewords: 136,
        ecc_codewords: 18, // 2 blocks of (68 data + 18 ecc)
        alignment_centers: &[6, 34],
    },
];

/// Encode UTF-8 text into a crisp `data:image/svg+xml;base64,...` QR code.
pub fn encode_svg_data_url(text: &str) -> Result<String, String> {
    let matrix = encode_matrix(text.as_bytes())?;
    let size = matrix.len();
    let border = 4usize;
    let total = size + border * 2;

    let mut path = String::with_capacity(size * size * 4);
    for (r, row) in matrix.iter().enumerate() {
        for (c, &dark) in row.iter().enumerate() {
            if dark {
                use std::fmt::Write as _;
                let _ = write!(path, "M{},{}h1v1h-1z", c + border, r + border);
            }
        }
    }

    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"crispEdges\"><rect width=\"{total}\" height=\"{total}\" fill=\"#ffffff\"/><path d=\"{path}\" fill=\"#000000\"/></svg>"
    );
    let b64 = base64::engine::general_purpose::STANDARD.encode(svg.as_bytes());
    Ok(format!("data:image/svg+xml;base64,{b64}"))
}

pub fn encode_matrix(payload: &[u8]) -> Result<Vec<Vec<bool>>, String> {
    // Byte mode header for versions 1..=9 is 4-bit mode (0100) + 8-bit length = 12 bits.
    let needed_bits = 4 + 8 + payload.len() * 8;
    let spec = VERSION_SPECS
        .iter()
        .find(|s| needed_bits <= s.data_codewords * 8)
        .ok_or_else(|| format!("QR payload too long ({} bytes)", payload.len()))?;

    // 1. Build data bitstream
    let mut bits: Vec<bool> = Vec::with_capacity(spec.data_codewords * 8);
    push_bits(&mut bits, 0b0100, 4); // Byte mode
    push_bits(&mut bits, payload.len() as u32, 8);
    for &b in payload {
        push_bits(&mut bits, b as u32, 8);
    }
    let capacity_bits = spec.data_codewords * 8;
    let term_len = (capacity_bits - bits.len()).min(4);
    push_bits(&mut bits, 0, term_len);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }

    let mut data_bytes = Vec::with_capacity(spec.data_codewords);
    for chunk in bits.chunks(8) {
        let mut v = 0u8;
        for &bit in chunk {
            v = (v << 1) | u8::from(bit);
        }
        data_bytes.push(v);
    }
    let pad_cycle = [0xECu8, 0x11u8];
    let mut pad_idx = 0usize;
    while data_bytes.len() < spec.data_codewords {
        data_bytes.push(pad_cycle[pad_idx % 2]);
        pad_idx += 1;
    }

    // 2. Compute Reed-Solomon ECC & interleave blocks
    let codewords = if spec.version == 6 {
        // Version 6-L has 2 blocks of (68 data, 18 ecc)
        let b1 = &data_bytes[0..68];
        let b2 = &data_bytes[68..136];
        let e1 = rs_compute_ecc(b1, spec.ecc_codewords);
        let e2 = rs_compute_ecc(b2, spec.ecc_codewords);
        let mut out = Vec::with_capacity(136 + 36);
        for i in 0..68 {
            out.push(b1[i]);
            out.push(b2[i]);
        }
        for i in 0..18 {
            out.push(e1[i]);
            out.push(e2[i]);
        }
        out
    } else {
        let ecc = rs_compute_ecc(&data_bytes, spec.ecc_codewords);
        let mut out = data_bytes;
        out.extend_from_slice(&ecc);
        out
    };

    // 3. Build function patterns
    let n = spec.size;
    let mut is_function = vec![vec![false; n]; n];
    let mut base = vec![vec![false; n]; n];

    // Timing patterns
    for i in 0..n {
        set_func(&mut base, &mut is_function, 6, i, i % 2 == 0);
        set_func(&mut base, &mut is_function, i, 6, i % 2 == 0);
    }

    // Finder patterns + separators
    draw_finder(&mut base, &mut is_function, 0, 0);
    draw_finder(&mut base, &mut is_function, 0, n - 7);
    draw_finder(&mut base, &mut is_function, n - 7, 0);

    // Alignment patterns
    for &r in spec.alignment_centers {
        for &c in spec.alignment_centers {
            let near_finder =
                (r <= 8 && c <= 8) || (r <= 8 && c >= n - 9) || (r >= n - 9 && c <= 8);
            if !near_finder {
                draw_alignment(&mut base, &mut is_function, r, c);
            }
        }
    }

    // Reserve format information areas + dark module
    draw_format_bits(&mut base, &mut is_function, 0);

    // 4. Place data bits in zig-zag order
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut right = n as isize - 1;
    let mut upward = true;
    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..n {
            let r = if upward { n - 1 - step } else { step };
            for dx in 0..2isize {
                let c = (right - dx) as usize;
                if !is_function[r][c] {
                    let dark = if bit_idx < total_bits {
                        ((codewords[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1) != 0
                    } else {
                        false
                    };
                    base[r][c] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }

    // 5. Evaluate all 8 masks and choose minimum penalty
    let mut best_matrix = base.clone();
    let mut best_penalty = u32::MAX;
    for mask in 0..8u8 {
        let mut candidate = base.clone();
        for r in 0..n {
            for c in 0..n {
                if !is_function[r][c] && mask_bit(mask, r, c) {
                    candidate[r][c] = !candidate[r][c];
                }
            }
        }
        draw_format_bits(&mut candidate, &mut is_function, mask);
        let penalty = penalty_score(&candidate);
        if penalty < best_penalty {
            best_penalty = penalty;
            best_matrix = candidate;
        }
    }

    Ok(best_matrix)
}

fn push_bits(out: &mut Vec<bool>, val: u32, len: usize) {
    for i in (0..len).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn set_func(mat: &mut [Vec<bool>], is_func: &mut [Vec<bool>], r: usize, c: usize, dark: bool) {
    mat[r][c] = dark;
    is_func[r][c] = true;
}

fn draw_finder(mat: &mut [Vec<bool>], is_func: &mut [Vec<bool>], top: usize, left: usize) {
    let n = mat.len() as isize;
    for dr in -1..=7isize {
        for dc in -1..=7isize {
            let r = top as isize + dr;
            let c = left as isize + dc;
            if r < 0 || c < 0 || r >= n || c >= n {
                continue;
            }
            let dark = if (0..=6).contains(&dr) && (0..=6).contains(&dc) {
                dr == 0
                    || dr == 6
                    || dc == 0
                    || dc == 6
                    || ((2..=4).contains(&dr) && (2..=4).contains(&dc))
            } else {
                false
            };
            set_func(mat, is_func, r as usize, c as usize, dark);
        }
    }
}

fn draw_alignment(mat: &mut [Vec<bool>], is_func: &mut [Vec<bool>], cr: usize, cc: usize) {
    for dr in -2..=2isize {
        for dc in -2..=2isize {
            let dist = dr.abs().max(dc.abs());
            let dark = dist == 0 || dist == 2;
            set_func(
                mat,
                is_func,
                (cr as isize + dr) as usize,
                (cc as isize + dc) as usize,
                dark,
            );
        }
    }
}

fn draw_format_bits(mat: &mut [Vec<bool>], is_func: &mut [Vec<bool>], mask: u8) {
    // Error Correction Level L format indicator = 0b01
    let data = (0b01u32 << 3) | u32::from(mask & 0b111);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let bits = ((data << 10) | rem) ^ 0x5412;

    let n = mat.len();
    // Copy 1: around top-left finder
    for i in 0..=5 {
        set_func(mat, is_func, i, 8, ((bits >> i) & 1) != 0);
    }
    set_func(mat, is_func, 7, 8, ((bits >> 6) & 1) != 0);
    set_func(mat, is_func, 8, 8, ((bits >> 7) & 1) != 0);
    set_func(mat, is_func, 8, 7, ((bits >> 8) & 1) != 0);
    for i in 9..15 {
        set_func(mat, is_func, 8, 14 - i, ((bits >> i) & 1) != 0);
    }

    // Copy 2: top-right & bottom-left
    for i in 0..8 {
        set_func(mat, is_func, 8, n - 1 - i, ((bits >> i) & 1) != 0);
    }
    for i in 8..15 {
        set_func(mat, is_func, n - 15 + i, 8, ((bits >> i) & 1) != 0);
    }
    // Always-dark module
    set_func(mat, is_func, n - 8, 8, true);
}

fn mask_bit(mask: u8, r: usize, c: usize) -> bool {
    match mask {
        0 => (r + c).is_multiple_of(2),
        1 => r.is_multiple_of(2),
        2 => c.is_multiple_of(3),
        3 => (r + c).is_multiple_of(3),
        4 => ((r / 2) + (c / 3)).is_multiple_of(2),
        5 => ((r * c) % 2) + ((r * c) % 3) == 0,
        6 => (((r * c) % 2) + ((r * c) % 3)).is_multiple_of(2),
        7 => (((r + c) % 2) + ((r * c) % 3)).is_multiple_of(2),
        _ => false,
    }
}

fn penalty_score(mat: &[Vec<bool>]) -> u32 {
    let n = mat.len();
    let mut score = 0u32;

    // Rule 1: adjacent modules in row/col with same color
    for row in mat {
        score += line_run_penalty(row.iter().copied());
    }
    for c in 0..n {
        score += line_run_penalty(mat.iter().map(|row| row[c]));
    }

    // Rule 2: 2x2 blocks of same color
    for r in 0..n - 1 {
        for c in 0..n - 1 {
            let v = mat[r][c];
            if mat[r][c + 1] == v && mat[r + 1][c] == v && mat[r + 1][c + 1] == v {
                score += 3;
            }
        }
    }

    // Rule 4: balance of dark modules
    let dark: usize = mat.iter().flatten().filter(|&&b| b).count();
    let total = n * n;
    let k = (dark * 20).abs_diff(total * 10).div_ceil(total);
    score += (k.saturating_sub(1) as u32) * 10;
    score
}

fn line_run_penalty(mut iter: impl Iterator<Item = bool>) -> u32 {
    let Some(mut prev) = iter.next() else {
        return 0;
    };
    let mut run = 1u32;
    let mut score = 0u32;
    for cur in iter {
        if cur == prev {
            run += 1;
        } else {
            if run >= 5 {
                score += run - 2;
            }
            prev = cur;
            run = 1;
        }
    }
    if run >= 5 {
        score += run - 2;
    }
    score
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            res ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D; // primitive polynomial x^8 + x^4 + x^3 + x^2 + 1
        }
        b >>= 1;
    }
    res
}

fn rs_generator_poly(degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree];
    poly[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            poly[j] = gf_mul(poly[j], root);
            if j + 1 < degree {
                poly[j] ^= poly[j + 1];
            }
        }
        root = gf_mul(root, 0x02);
    }
    poly
}

fn rs_compute_ecc(data: &[u8], degree: usize) -> Vec<u8> {
    let gen = rs_generator_poly(degree);
    let mut rem = vec![0u8; degree];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[degree - 1] = 0;
        for j in 0..degree {
            rem[j] ^= gf_mul(gen[j], factor);
        }
    }
    rem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_netease_qr_url_to_valid_svg_data_url() {
        let url = "http://music.163.com/login?codekey=9d4d2c7a-6a21-4c4b-9c83-2d2c3f6f99ab";
        let matrix = encode_matrix(url.as_bytes()).unwrap();
        // 72 bytes fits in Version 4 (33x33)
        assert_eq!(matrix.len(), 33);
        assert_eq!(matrix[0].len(), 33);
        // Top-left finder corners must be dark
        assert!(matrix[0][0]);
        assert!(matrix[0][6]);
        assert!(matrix[6][0]);
        assert!(matrix[3][3]);
        // Separator around finder must be light
        assert!(!matrix[7][0]);
        assert!(!matrix[0][7]);

        let data_url = encode_svg_data_url(url).unwrap();
        assert!(data_url.starts_with("data:image/svg+xml;base64,"));
        let decoded = String::from_utf8(
            base64::engine::general_purpose::STANDARD
                .decode(data_url.strip_prefix("data:image/svg+xml;base64,").unwrap())
                .unwrap(),
        )
        .unwrap();
        assert!(decoded.starts_with("<svg "));
        assert!(decoded.contains("viewBox=\"0 0 41 41\""));
        assert!(decoded.ends_with("</svg>"));
    }

    #[test]
    fn reed_solomon_matches_known_version1_vector() {
        // ISO/IEC 18004 Annex I example: "HELLO WORLD" (Version 1-M) -> verify generator poly degree 7 for V1-L
        let gen = rs_generator_poly(7);
        assert_eq!(gen, vec![127, 122, 154, 164, 11, 68, 117]);
    }
}
