// SPDX-License-Identifier: GPL-3.0-only
//! Fixed 16x16 ECC200, ASCII encoding; 12 data + 12 parity codewords.
use anyhow::{bail, Result};
fn mul(mut a: u16, mut b: u16) -> u8 {
    let mut out = 0;
    while b != 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        a <<= 1;
        if a & 256 != 0 {
            a ^= 0x12d;
        }
        b >>= 1;
    }
    out as u8
}
pub fn codewords(value: &str) -> Result<Vec<u8>> {
    let v = value.as_bytes();
    if v.is_empty() || v.iter().any(|b| !(32..=126).contains(b)) {
        bail!("Data Matrix ID must be printable ASCII");
    }
    let mut d = Vec::new();
    let mut i = 0;
    while i < v.len() {
        if i + 1 < v.len() && v[i].is_ascii_digit() && v[i + 1].is_ascii_digit() {
            d.push(130 + (v[i] - 48) * 10 + (v[i + 1] - 48));
            i += 2;
        } else {
            d.push(v[i] + 1);
            i += 1;
        }
    }
    if d.len() > 12 {
        bail!("ID exceeds 16x16 Data Matrix: 12 ASCII codewords / 24 consecutive digits");
    }
    if d.len() < 12 {
        d.push(129);
    }
    while d.len() < 12 {
        let x = 130 + (149 * (d.len() + 1)) % 253;
        d.push(if x > 254 { x - 254 } else { x } as u8);
    }
    let mut gen = vec![1u8];
    let mut root = 1u8;
    for _ in 0..12 {
        root = mul(root.into(), 2);
        let mut next = vec![0; gen.len() + 1];
        for (j, &a) in gen.iter().enumerate() {
            next[j] ^= a;
            next[j + 1] ^= mul(a.into(), root.into());
        }
        gen = next;
    }
    let mut work = d.clone();
    work.resize(24, 0);
    for i in 0..12 {
        let v = work[i];
        for (j, &g) in gen.iter().enumerate() {
            work[i + j] ^= mul(v.into(), g.into());
        }
    }
    d.extend_from_slice(&work[12..]);
    Ok(d)
}
// Mapping of the 14x14 data region: codeword bit index, -1=white, -2=black.
const MAP: [[i16; 14]; 14] = [
    [8, 9, 21, 22, 23, 26, 27, 28, 96, 97, 59, 60, 61, 62],
    [10, 11, 12, 32, 33, 29, 30, 31, 98, 99, 100, 104, 105, 63],
    [13, 14, 15, 34, 35, 36, 88, 89, 101, 102, 103, 106, 107, 108],
    [4, 40, 41, 37, 38, 39, 90, 91, 92, 112, 113, 109, 110, 111],
    [7, 42, 43, 44, 80, 81, 93, 94, 95, 114, 115, 116, 0, 1],
    [49, 45, 46, 47, 82, 83, 84, 120, 121, 117, 118, 119, 2, 3],
    [51, 52, 72, 73, 85, 86, 87, 122, 123, 124, 168, 169, 5, 6],
    [
        54, 55, 74, 75, 76, 128, 129, 125, 126, 127, 170, 171, 172, 48,
    ],
    [
        64, 65, 77, 78, 79, 130, 131, 132, 160, 161, 173, 174, 175, 50,
    ],
    [
        66, 67, 68, 136, 137, 133, 134, 135, 162, 163, 164, 176, 177, 53,
    ],
    [
        69, 70, 71, 138, 139, 140, 152, 153, 165, 166, 167, 178, 179, 180,
    ],
    [
        56, 144, 145, 141, 142, 143, 154, 155, 156, 184, 185, 181, 182, 183,
    ],
    [
        57, 146, 147, 148, 16, 17, 157, 158, 159, 186, 187, 188, -2, -1,
    ],
    [58, 149, 150, 151, 18, 19, 20, 24, 25, 189, 190, 191, -1, -2],
];
pub fn modules(value: &str) -> Result<[[bool; 16]; 16]> {
    let d = codewords(value)?;
    let mut g = [[false; 16]; 16];
    for c in 0..16 {
        g[0][c] = c % 2 == 0;
        g[15][c] = true;
    }
    for r in 0..14 {
        g[r + 1][0] = true;
        g[r + 1][15] = r % 2 == 0;
        for c in 0..14 {
            let k = MAP[r][c];
            g[r + 1][c + 1] = if k < 0 {
                k == -2
            } else {
                let k = k as usize;
                d[k / 8] & (128 >> (k % 8)) != 0
            };
        }
    }
    Ok(g)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn golden() {
        assert_eq!(
            codewords("S427B19A").unwrap(),
            vec![
                84, 172, 56, 67, 149, 66, 129, 56, 206, 101, 251, 147, 129, 39, 194, 93, 240, 123,
                52, 172, 82, 196, 223, 27
            ]
        );
        assert!(codewords("ABCDEFGHIJKLM").is_err());
        assert!(codewords("123456789012345678901234").is_ok());
    }
}
