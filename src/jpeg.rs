//! Decodificador JPEG (baseline e progressivo, Huffman, 8 bits, cinza ou YCbCr).
use crate::gfx::Image;
use crate::png::MAX_PIXELS;

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55,
    62, 63,
];

#[derive(Clone, Default)]
struct Huffman {
    counts: [u16; 17],
    symbols: Vec<u8>,
}

struct Component {
    id: u8,
    h: usize,
    v: usize,
    quant: usize,
    dc: usize,
    ac: usize,
    /// Blocos na grade intercalada.
    bw: usize,
    bh: usize,
    coefs: Vec<[i16; 64]>,
    pred: i32,
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u32,
    n: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        if self.n == 0 {
            let mut b = self.d.get(self.pos).copied().unwrap_or(0);
            if b == 0xff {
                if self.d.get(self.pos + 1) == Some(&0) {
                    self.pos += 2;
                } else {
                    b = 0; // marcador: completa com zeros
                }
            } else {
                self.pos += 1;
            }
            self.buf = b as u32;
            self.n = 8;
        }
        self.n -= 1;
        (self.buf >> self.n) & 1
    }
    fn get(&mut self, n: u32) -> i32 {
        (0..n).fold(0, |v, _| (v << 1) | self.bit() as i32)
    }
    fn signed(&mut self, n: u32) -> i32 {
        let v = self.get(n);
        if n > 0 && v < 1 << (n - 1) {
            v - (1 << n) + 1
        } else {
            v
        }
    }
    fn decode(&mut self, h: &Huffman) -> Result<u8, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..=16 {
            code |= self.bit() as i32;
            let count = h.counts[len] as i32;
            if code - first < count {
                return h.symbols.get((index + code - first) as usize).copied().ok_or_else(|| "JPEG corrompido".into());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("JPEG corrompido".into())
    }
}

struct Scan {
    ss: usize,
    se: usize,
    ah: u32,
    al: u32,
    progressive: bool,
}

fn block(bits: &mut Bits, c: &mut Component, at: usize, s: &Scan, dc: &[Huffman], ac: &[Huffman], eob: &mut u32) -> Result<(), String> {
    let coef = &mut c.coefs[at];
    if s.ss == 0 {
        if s.ah == 0 {
            let t = bits.decode(&dc[c.dc])? as u32;
            c.pred = c.pred.wrapping_add(bits.signed(t.min(16)));
            coef[0] = (c.pred << s.al) as i16;
        } else if bits.bit() != 0 {
            coef[0] |= 1 << s.al;
        }
        if s.progressive {
            return Ok(());
        }
    }
    let start = s.ss.max(1);
    if s.ah == 0 {
        if *eob > 0 {
            *eob -= 1;
            return Ok(());
        }
        let mut k = start;
        while k <= s.se {
            let rs = bits.decode(&ac[c.ac])?;
            let (r, size) = ((rs >> 4) as u32, (rs & 15) as u32);
            if size == 0 {
                if r == 15 {
                    k += 16;
                    continue;
                }
                if s.progressive && r > 0 {
                    *eob = (1 << r) + bits.get(r) as u32 - 1;
                }
                break;
            }
            k += r as usize;
            if k > 63 {
                return Err("JPEG corrompido".into());
            }
            coef[ZIGZAG[k]] = (bits.signed(size) << s.al) as i16;
            k += 1;
        }
        return Ok(());
    }
    // refinamento progressivo dos coeficientes AC
    let bit = 1i16 << s.al;
    let refine = |bits: &mut Bits, v: &mut i16| {
        if bits.bit() != 0 && *v & bit == 0 {
            *v = v.wrapping_add(if *v > 0 { bit } else { -bit });
        }
    };
    let mut k = start;
    if *eob == 0 {
        while k <= s.se {
            let rs = bits.decode(&ac[c.ac])?;
            let (mut r, size) = ((rs >> 4) as u32, rs & 15);
            let mut new = 0;
            if size != 0 {
                new = if bits.bit() != 0 { bit } else { -bit };
            } else if r != 15 {
                *eob = 1 << r;
                *eob += bits.get(r) as u32;
                break;
            }
            while k <= s.se {
                let v = &mut coef[ZIGZAG[k]];
                if *v != 0 {
                    refine(bits, v);
                } else if r == 0 {
                    break;
                } else {
                    r -= 1;
                }
                k += 1;
            }
            if new != 0 && k <= s.se {
                coef[ZIGZAG[k]] = new;
            }
            k += 1;
        }
    }
    if *eob > 0 {
        while k <= s.se {
            let v = &mut coef[ZIGZAG[k]];
            if *v != 0 {
                refine(bits, v);
            }
            k += 1;
        }
        *eob -= 1;
    }
    Ok(())
}

fn idct(coef: &[i16; 64], q: &[u16; 64], cos: &[[f32; 8]; 8], out: &mut [u8], stride: usize) {
    let mut tmp = [0f32; 64];
    for y in 0..8 {
        for x in 0..8 {
            tmp[y * 8 + x] = (0..8).map(|u| coef[y * 8 + u] as f32 * q[y * 8 + u] as f32 * cos[u][x]).sum();
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let v: f32 = (0..8).map(|u| tmp[u * 8 + x] * cos[u][y]).sum();
            out[y * stride + x] = (v + 128.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

pub fn decode(d: &[u8]) -> Result<Image, String> {
    if !d.starts_with(&[0xff, 0xd8]) {
        return Err("não é um JPEG".into());
    }
    let mut quant = [[0u16; 64]; 4];
    let (mut dc, mut ac) = (vec![Huffman::default(); 4], vec![Huffman::default(); 4]);
    let mut comps: Vec<Component> = Vec::new();
    let (mut w, mut h, mut hmax, mut vmax) = (0, 0, 1, 1);
    let (mut progressive, mut restart, mut pos, mut scans) = (false, 0usize, 2, 0);
    let bad = || "JPEG corrompido".to_string();
    while pos + 1 < d.len() {
        if d[pos] != 0xff {
            pos += 1;
            continue;
        }
        let marker = d[pos + 1];
        pos += 2;
        match marker {
            0xd9 => break,
            0x00 | 0x01 | 0xd0..=0xd8 | 0xff => {
                if marker == 0xff {
                    pos -= 1;
                }
                continue;
            }
            _ => {}
        }
        let len = u16::from_be_bytes(d.get(pos..pos + 2).ok_or_else(bad)?.try_into().unwrap()) as usize;
        let body = d.get(pos + 2..pos + len).ok_or_else(bad)?;
        pos += len;
        match marker {
            0xc0..=0xc2 => {
                if body.len() < 6 || body[0] != 8 {
                    return Err("JPEG com precisão não suportada".into());
                }
                progressive = marker == 0xc2;
                h = u16::from_be_bytes([body[1], body[2]]) as usize;
                w = u16::from_be_bytes([body[3], body[4]]) as usize;
                let n = body[5] as usize;
                if w == 0 || h == 0 || w * h > MAX_PIXELS || !(n == 1 || n == 3) || body.len() < 6 + n * 3 || !comps.is_empty() {
                    return Err("JPEG não suportado (tamanho ou cores)".into());
                }
                for c in body[6..6 + n * 3].chunks(3) {
                    let (ch, cv) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
                    if !(1..=4).contains(&ch) || !(1..=4).contains(&cv) || c[2] > 3 {
                        return Err(bad());
                    }
                    hmax = hmax.max(ch);
                    vmax = vmax.max(cv);
                    comps.push(Component { id: c[0], h: ch, v: cv, quant: c[2] as usize, dc: 0, ac: 0, bw: 0, bh: 0, coefs: Vec::new(), pred: 0 });
                }
                for c in &mut comps {
                    c.bw = w.div_ceil(8 * hmax) * c.h;
                    c.bh = h.div_ceil(8 * vmax) * c.v;
                    c.coefs = vec![[0; 64]; c.bw * c.bh];
                }
            }
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return Err("tipo de JPEG não suportado".into()),
            0xdb => {
                let mut i = 0;
                while i < body.len() {
                    let (wide, id) = (body[i] >> 4 != 0, (body[i] & 3) as usize);
                    i += 1;
                    for k in 0..64 {
                        let v = if wide {
                            i += 2;
                            u16::from_be_bytes(body.get(i - 2..i).ok_or_else(bad)?.try_into().unwrap())
                        } else {
                            i += 1;
                            *body.get(i - 1).ok_or_else(bad)? as u16
                        };
                        quant[id][ZIGZAG[k]] = v;
                    }
                }
            }
            0xc4 => {
                let mut i = 0;
                while i + 17 <= body.len() {
                    let (class, id) = (body[i] >> 4, (body[i] & 3) as usize);
                    let mut t = Huffman::default();
                    for l in 1..=16 {
                        t.counts[l] = body[i + l] as u16;
                    }
                    let n: usize = t.counts.iter().map(|&c| c as usize).sum();
                    t.symbols = body.get(i + 17..i + 17 + n).ok_or_else(bad)?.to_vec();
                    i += 17 + n;
                    if class == 0 {
                        dc[id] = t;
                    } else {
                        ac[id] = t;
                    }
                }
            }
            0xdd => restart = u16::from_be_bytes(body.get(..2).ok_or_else(bad)?.try_into().unwrap()) as usize,
            0xda => {
                scans += 1;
                if scans > 64 {
                    return Err(bad());
                }
                let n = *body.first().ok_or_else(bad)? as usize;
                if body.len() < 4 + n * 2 {
                    return Err(bad());
                }
                let mut list = Vec::new();
                for s in body[1..1 + n * 2].chunks(2) {
                    let i = comps.iter().position(|c| c.id == s[0]).ok_or_else(bad)?;
                    comps[i].dc = (s[1] >> 4 & 3) as usize;
                    comps[i].ac = (s[1] & 3) as usize;
                    comps[i].pred = 0;
                    list.push(i);
                }
                let scan = Scan {
                    ss: body[1 + n * 2] as usize,
                    se: (body[2 + n * 2] as usize).min(63),
                    ah: (body[3 + n * 2] >> 4) as u32,
                    al: (body[3 + n * 2] & 15).min(13) as u32,
                    progressive,
                };
                if list.is_empty() {
                    return Err(bad());
                }
                let mut bits = Bits { d, pos, buf: 0, n: 0 };
                // um componente só: percorre os blocos dele; vários: por MCU
                let (cols, rows) = if list.len() == 1 {
                    let c = &comps[list[0]];
                    ((w * c.h).div_ceil(hmax).div_ceil(8), (h * c.v).div_ceil(vmax).div_ceil(8))
                } else {
                    (w.div_ceil(8 * hmax), h.div_ceil(8 * vmax))
                };
                let (mut eob, mut count) = (0, 0);
                for my in 0..rows {
                    for mx in 0..cols {
                        if restart > 0 && count == restart {
                            count = 0;
                            eob = 0;
                            bits.n = 0;
                            while bits.pos + 1 < d.len() && !(d[bits.pos] == 0xff && (0xd0..=0xd7).contains(&d[bits.pos + 1])) {
                                bits.pos += 1;
                            }
                            bits.pos += 2;
                            for &i in &list {
                                comps[i].pred = 0;
                            }
                        }
                        count += 1;
                        for &i in &list {
                            let c = &mut comps[i];
                            if list.len() == 1 {
                                let at = my * c.bw + mx;
                                block(&mut bits, c, at, &scan, &dc, &ac, &mut eob)?;
                            } else {
                                for by in 0..c.v {
                                    for bx in 0..c.h {
                                        let at = (my * c.v + by) * c.bw + mx * c.h + bx;
                                        block(&mut bits, c, at, &scan, &dc, &ac, &mut eob)?;
                                    }
                                }
                            }
                        }
                    }
                }
                pos = bits.pos.min(d.len());
            }
            _ => {}
        }
    }
    if comps.is_empty() || scans == 0 {
        return Err(bad());
    }
    let mut cos = [[0f32; 8]; 8];
    for (u, row) in cos.iter_mut().enumerate() {
        let scale = if u == 0 { 0.125f32.sqrt() } else { 0.5 };
        for (x, v) in row.iter_mut().enumerate() {
            *v = scale * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos();
        }
    }
    let planes: Vec<(Vec<u8>, usize)> = comps
        .iter()
        .map(|c| {
            let stride = c.bw * 8;
            let mut p = vec![0; stride * c.bh * 8];
            for (i, coef) in c.coefs.iter().enumerate() {
                let at = (i / c.bw) * 8 * stride + (i % c.bw) * 8;
                idct(coef, &quant[c.quant], &cos, &mut p[at..], stride);
            }
            (p, stride)
        })
        .collect();
    let mut img = Image::new(w as u32, h as u32);
    for y in 0..h {
        for x in 0..w {
            let get = |i: usize| {
                let c = &comps[i];
                let (p, stride) = &planes[i];
                p[(y * c.v / vmax) * stride + x * c.h / hmax] as f32
            };
            let rgb = if comps.len() == 1 {
                [get(0); 3]
            } else {
                let (l, cb, cr) = (get(0), get(1) - 128.0, get(2) - 128.0);
                [l + 1.402 * cr, l - 0.344136 * cb - 0.714136 * cr, l + 1.772 * cb]
            };
            let [r, g, b] = rgb.map(|v| v.round().clamp(0.0, 255.0) as u8);
            img.set(x, y, [r, g, b, 255]);
        }
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    #[test]
    fn baseline_e_progressivo() {
        // gerados com Pillow: vermelho à esquerda, azul à direita
        for data in [include_bytes!("../testdata/base.jpg").as_slice(), include_bytes!("../testdata/prog.jpg")] {
            let img = super::decode(data).unwrap();
            assert_eq!((img.w, img.h), (37, 21));
            let (a, b) = (img.get(4, 10), img.get(32, 10));
            assert!(a[0] > 230 && a[2] < 30, "{a:?}");
            assert!(b[2] > 230 && b[0] < 30, "{b:?}");
        }
        assert!(super::decode(&[0xff, 0xd8, 0xff, 0xda, 0, 3, 9]).is_err());
    }
}
