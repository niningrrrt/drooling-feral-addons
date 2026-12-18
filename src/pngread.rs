//! Legge un PNG (il contrario di `png.rs`, che li scrive), senza librerie: serve per prendere la
//! texture VANILLA delle elytra dalle risorse del gioco (anche quella di un resource pack) e partire
//! da li' nell'editor.
//!
//! Un PNG e' fatto di "pezzi" (chunk): `IHDR` (grandezza e tipo), `PLTE` (tavolozza), `IDAT` (i
//! pixel compressi con zlib/DEFLATE), `IEND`. Qui: DEFLATE completo (blocchi non compressi, Huffman
//! fisso e dinamico) e i 5 filtri delle righe. Solo 8 bit per canale (come le texture di Minecraft).

/// Un'immagine letta: larghezza, altezza e pixel 0xAARRGGBB riga per riga.
pub struct Decoded {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

pub fn decode(bytes: &[u8]) -> Option<Decoded> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 8 || bytes[..8] != SIGNATURE {
        return None;
    }
    let (mut w, mut h, mut color_type, mut depth) = (0usize, 0usize, 0u8, 0u8);
    let mut palette: Vec<u32> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut data: Vec<u8> = Vec::new();
    let mut at = 8;
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
        let kind = &bytes[at + 4..at + 8];
        let body = bytes.get(at + 8..at + 8 + len)?;
        match kind {
            b"IHDR" => {
                w = u32::from_be_bytes(body[0..4].try_into().ok()?) as usize;
                h = u32::from_be_bytes(body[4..8].try_into().ok()?) as usize;
                depth = body[8];
                color_type = body[9];
                // Interlacciato (Adam7): le texture di Minecraft non lo usano.
                if body[12] != 0 {
                    return None;
                }
            }
            b"PLTE" => {
                palette = body.chunks(3).map(|c| 0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect();
            }
            b"tRNS" => trns = body.to_vec(),
            b"IDAT" => data.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    if depth != 8 || w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    // Byte per pixel di ogni tipo: 0 grigio, 2 RGB, 3 tavolozza, 4 grigio+alfa, 6 RGBA.
    let bpp = match color_type {
        0 | 3 => 1,
        4 => 2,
        2 => 3,
        6 => 4,
        _ => return None,
    };
    let raw = inflate(data.get(2..)?)?; // i primi 2 byte sono l'intestazione zlib
    let stride = w * bpp;
    if raw.len() < h * (stride + 1) {
        return None;
    }
    // Togliere i filtri: ogni riga inizia con un byte che dice come e' stata "predetta".
    let mut rows = vec![0u8; h * stride];
    for y in 0..h {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= bpp { rows[y * stride + x - bpp] as i32 } else { 0 };
            let b = if y > 0 { rows[(y - 1) * stride + x] as i32 } else { 0 };
            let c = if x >= bpp && y > 0 { rows[(y - 1) * stride + x - bpp] as i32 } else { 0 };
            let predicted = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => paeth(a, b, c),
                _ => return None,
            };
            rows[y * stride + x] = (line[x] as i32 + predicted) as u8;
        }
    }
    let px = rows
        .chunks(bpp)
        .map(|p| match color_type {
            0 => 0xFF00_0000 | (p[0] as u32) * 0x01_0101,
            4 => (p[1] as u32) << 24 | (p[0] as u32) * 0x01_0101,
            2 => 0xFF00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32,
            6 => (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32,
            _ => {
                let i = p[0] as usize;
                let color = palette.get(i).copied().unwrap_or(0xFF00_0000);
                let alpha = trns.get(i).copied().unwrap_or(0xFF) as u32;
                (alpha << 24) | (color & 0x00FF_FFFF)
            }
        })
        .collect();
    Some(Decoded { w, h, px })
}

fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

// ============================================================================ DEFLATE

/// Legge i bit dal meno importante al piu' importante, come vuole DEFLATE.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
}

impl Bits<'_> {
    fn get(&mut self, n: u32) -> Option<u32> {
        let mut out = 0;
        for i in 0..n {
            let byte = *self.data.get(self.pos)?;
            out |= (((byte >> self.bit) & 1) as u32) << i;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.pos += 1;
            }
        }
        Some(out)
    }
}

/// Un codice di Huffman "canonico": quanti codici per lunghezza e i simboli in ordine.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Huffman {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut offsets = [0u16; 16];
        for i in 1..16 {
            offsets[i] = offsets[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (symbol, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offsets[l as usize] as usize] = symbol as u16;
                offsets[l as usize] += 1;
            }
        }
        Huffman { counts, symbols }
    }

    fn decode(&self, bits: &mut Bits) -> Option<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.get(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self.symbols.get((index + code - first) as usize).copied();
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

pub fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut bits = Bits { data, pos: 0, bit: 0 };
    loop {
        let last = bits.get(1)?;
        match bits.get(2)? {
            0 => {
                // Blocco non compresso: si riparte dal byte intero.
                if bits.bit != 0 {
                    bits.bit = 0;
                    bits.pos += 1;
                }
                let len = u16::from_le_bytes([*data.get(bits.pos)?, *data.get(bits.pos + 1)?]) as usize;
                bits.pos += 4;
                out.extend_from_slice(data.get(bits.pos..bits.pos + len)?);
                bits.pos += len;
            }
            1 => {
                let mut lengths = [0u8; 288];
                lengths[..144].fill(8);
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                lengths[280..].fill(8);
                let lit = Huffman::new(&lengths);
                let dist = Huffman::new(&[5u8; 30]);
                block(&mut bits, &mut out, &lit, &dist)?;
            }
            2 => {
                let hlit = bits.get(5)? as usize + 257;
                let hdist = bits.get(5)? as usize + 1;
                let hclen = bits.get(4)? as usize + 4;
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut code_lengths = [0u8; 19];
                for &i in ORDER.iter().take(hclen) {
                    code_lengths[i] = bits.get(3)? as u8;
                }
                let codes = Huffman::new(&code_lengths);
                let mut lengths = vec![0u8; hlit + hdist];
                let mut i = 0;
                while i < hlit + hdist {
                    let symbol = codes.decode(&mut bits)?;
                    let (value, repeat) = match symbol {
                        0..=15 => (symbol as u8, 1),
                        16 => (*lengths.get(i.checked_sub(1)?)?, 3 + bits.get(2)? as usize),
                        17 => (0, 3 + bits.get(3)? as usize),
                        _ => (0, 11 + bits.get(7)? as usize),
                    };
                    for _ in 0..repeat {
                        *lengths.get_mut(i)? = value;
                        i += 1;
                    }
                }
                let lit = Huffman::new(&lengths[..hlit]);
                let dist = Huffman::new(&lengths[hlit..]);
                block(&mut bits, &mut out, &lit, &dist)?;
            }
            _ => return None,
        }
        if last == 1 {
            return Some(out);
        }
    }
}

fn block(bits: &mut Bits, out: &mut Vec<u8>, lit: &Huffman, dist: &Huffman) -> Option<()> {
    loop {
        let symbol = lit.decode(bits)? as usize;
        if symbol < 256 {
            out.push(symbol as u8);
        } else if symbol == 256 {
            return Some(());
        } else {
            let i = symbol - 257;
            let len = *LEN_BASE.get(i)? as usize + bits.get(*LEN_EXTRA.get(i)? as u32)? as usize;
            let d = dist.decode(bits)? as usize;
            let back = *DIST_BASE.get(d)? as usize + bits.get(*DIST_EXTRA.get(d)? as u32)? as usize;
            let start = out.len().checked_sub(back)?;
            for k in 0..len {
                let byte = out[start + k];
                out.push(byte);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rilegge_quello_che_scrive_png_rs() {
        // `png.rs` scrive blocchi non compressi: rileggiamo un'immagine 3x2.
        let px = vec![0xFF11_2233, 0x0000_0000, 0x80FF_FFFF, 0xFF00_FF00, 0xFF00_00FF, 0xFFFF_0000];
        let bytes = crate::png::encode(3, 2, &px);
        let img = decode(&bytes).expect("png letto");
        assert_eq!((img.w, img.h), (3, 2));
        assert_eq!(img.px, px);
    }

    #[test]
    fn legge_le_elytra_vanilla() {
        // La texture vera del gioco (compressa con Huffman dinamico), se c'e' su questo PC.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../_official-nightly/game/horizon-windows-x64/.local/horizon-client/26.3/assets/minecraft/textures/entity/equipment/wings/elytra.png"
        );
        let Ok(bytes) = std::fs::read(path) else { return };
        let img = decode(&bytes).expect("elytra.png letta");
        assert_eq!((img.w, img.h), (64, 32));
        // Vanilla colora solo la faccia esterna (da x = 36) e un bordo; la faccia interna e' vuota.
        assert_eq!(img.px[10 * 64 + 40] >> 24, 0xFF);
        assert_eq!(img.px[10 * 64 + 28] >> 24, 0);
        assert_eq!(img.px[0] >> 24, 0);
    }
}
