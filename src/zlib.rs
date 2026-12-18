//! DEFLATE/zlib (RFC 1950/1951), só descompressão. Usado por PNG e .love.

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    count: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32, String> {
        while self.count < n {
            let b = *self.data.get(self.pos).ok_or("dados comprimidos truncados")?;
            self.pos += 1;
            self.buf |= (b as u32) << self.count;
            self.count += 8;
        }
        let v = self.buf & ((1u32 << n) - 1);
        self.buf >>= n;
        self.count -= n;
        Ok(v)
    }
}

/// Huffman canônico: quantos códigos de cada tamanho e os símbolos em ordem.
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
        let mut symbols = vec![0; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l > 0 {
                symbols[offsets[l as usize] as usize] = s as u16;
                offsets[l as usize] += 1;
            }
        }
        Huffman { counts, symbols }
    }

    fn decode(&self, bits: &mut Bits) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.take(1)? as i32;
            let count = self.counts[len] as i32;
            if code - first < count {
                return Ok(self.symbols[(index + code - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("código Huffman inválido".into())
    }
}

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Descomprime um fluxo DEFLATE; `limit` protege contra "bombas".
pub fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let mut bits = Bits { data, pos: 0, buf: 0, count: 0 };
    let mut out = Vec::new();
    let too_big = || "arquivo descomprimido grande demais".to_string();
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => {
                bits.buf = 0;
                bits.count = 0;
                let head = data.get(bits.pos..bits.pos + 4).ok_or("bloco truncado")?;
                let len = u16::from_le_bytes([head[0], head[1]]) as usize;
                bits.pos += 4;
                out.extend_from_slice(data.get(bits.pos..bits.pos + len).ok_or("bloco truncado")?);
                bits.pos += len;
                if out.len() > limit {
                    return Err(too_big());
                }
            }
            kind @ (1 | 2) => {
                let (lit, dist) = if kind == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huffman::new(&l), Huffman::new(&[5; 30]))
                } else {
                    dynamic_tables(&mut bits)?
                };
                loop {
                    let sym = lit.decode(&mut bits)? as usize;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let i = sym - 257;
                        if i >= 29 {
                            return Err("comprimento inválido".into());
                        }
                        let len = LEN_BASE[i] as usize + bits.take(LEN_EXTRA[i] as u32)? as usize;
                        let d = dist.decode(&mut bits)? as usize;
                        if d >= 30 {
                            return Err("distância inválida".into());
                        }
                        let back = DIST_BASE[d] as usize + bits.take(DIST_EXTRA[d] as u32)? as usize;
                        if back > out.len() {
                            return Err("distância inválida".into());
                        }
                        let start = out.len() - back;
                        for k in 0..len {
                            out.push(out[start + k]);
                        }
                    }
                    if out.len() > limit {
                        return Err(too_big());
                    }
                }
            }
            _ => return Err("bloco DEFLATE inválido".into()),
        }
        if last {
            return Ok(out);
        }
    }
}

fn dynamic_tables(bits: &mut Bits) -> Result<(Huffman, Huffman), String> {
    let nlit = bits.take(5)? as usize + 257;
    let ndist = bits.take(5)? as usize + 1;
    let ncode = bits.take(4)? as usize + 4;
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let mut cl = [0u8; 19];
    for &i in &ORDER[..ncode] {
        cl[i] = bits.take(3)? as u8;
    }
    let cl = Huffman::new(&cl);
    let mut lengths = Vec::new();
    while lengths.len() < nlit + ndist {
        let (value, times) = match cl.decode(bits)? {
            s @ 0..=15 => (s as u8, 1),
            16 => (*lengths.last().ok_or("repetição inválida")?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            _ => (0, 11 + bits.take(7)?),
        };
        lengths.extend(std::iter::repeat(value).take(times as usize));
    }
    if lengths.len() != nlit + ndist {
        return Err("tabela inválida".into());
    }
    Ok((Huffman::new(&lengths[..nlit]), Huffman::new(&lengths[nlit..])))
}

pub fn gzip(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if data.len() < 18 || data[..3] != [0x1f, 0x8b, 8] {
        return Err("cabeçalho gzip inválido".into());
    }
    let flags = data[3];
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + u16::from_le_bytes([data[10], data[11]]) as usize;
    }
    for bit in [8, 16] {
        if flags & bit != 0 {
            at += data.get(at..).and_then(|d| d.iter().position(|&b| b == 0)).ok_or("gzip truncado")? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    inflate(data.get(at..).ok_or("gzip truncado")?, limit)
}

pub fn zlib(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6 || data[0] & 15 != 8 || data[1] & 32 != 0 {
        return Err("cabeçalho zlib inválido".into());
    }
    inflate(&data[2..], limit)
}
/// Comprime com LZ77 e códigos de Huffman fixos.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    const LEN: [(u16, u8); 29] = [
        (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 1), (13, 1), (15, 1), (17, 1), (19, 2), (23, 2),
        (27, 2), (31, 2), (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4), (115, 4), (131, 5), (163, 5), (195, 5),
        (227, 5), (258, 0),
    ];
    const DIST: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193,
        12289, 16385, 24577,
    ];
    struct Bits {
        out: Vec<u8>,
        acc: u32,
        n: u32,
    }
    impl Bits {
        fn put(&mut self, value: u32, count: u32) {
            self.acc |= value << self.n;
            self.n += count;
            while self.n >= 8 {
                self.out.push(self.acc as u8);
                self.acc >>= 8;
                self.n -= 8;
            }
        }
        /// Códigos de Huffman são gravados do bit mais alto para o mais baixo.
        fn code(&mut self, code: u32, count: u32) {
            self.put(code.reverse_bits() >> (32 - count), count);
        }
        fn symbol(&mut self, s: u32) {
            match s {
                0..=143 => self.code(0x30 + s, 8),
                144..=255 => self.code(0x190 + s - 144, 9),
                256..=279 => self.code(s - 256, 7),
                _ => self.code(0xc0 + s - 280, 8),
            }
        }
    }
    let mut b = Bits { out: Vec::new(), acc: 0, n: 0 };
    b.put(1, 1); // último bloco
    b.put(1, 2); // Huffman fixo
    let hash = |i: usize| ((data[i] as usize) << 10 ^ (data[i + 1] as usize) << 5 ^ data[i + 2] as usize) & 0x7fff;
    let mut head = vec![usize::MAX; 0x8000];
    let mut i = 0;
    while i < data.len() {
        let (mut len, mut dist) = (0, 0);
        if i + 2 < data.len() {
            let h = hash(i);
            let j = head[h];
            head[h] = i;
            if j != usize::MAX && i - j <= 32768 {
                len = data[j..].iter().zip(&data[i..]).take(258).take_while(|(a, b)| a == b).count();
                dist = i - j;
            }
        }
        if len < 3 {
            b.symbol(data[i] as u32);
            i += 1;
            continue;
        }
        let l = LEN.iter().rposition(|&(base, _)| base as usize <= len).unwrap();
        b.symbol(257 + l as u32);
        b.put((len - LEN[l].0 as usize) as u32, LEN[l].1 as u32);
        let d = DIST.iter().rposition(|&base| base as usize <= dist).unwrap();
        b.code(d as u32, 5);
        b.put((dist - DIST[d] as usize) as u32, (d as u32 / 2).saturating_sub(1));
        for k in i + 1..(i + len).min(data.len().saturating_sub(2)) {
            head[hash(k)] = k;
        }
        i += len;
    }
    b.symbol(256);
    b.put(0, 7);
    b.out
}

/// "deflate", "zlib" ou "gzip".
pub fn compress(format: &str, data: &[u8]) -> Option<Vec<u8>> {
    let body = deflate(data);
    Some(match format {
        "deflate" => body,
        "zlib" => {
            let (mut a, mut s) = (1u32, 0u32);
            for &x in data {
                a = (a + x as u32) % 65521;
                s = (s + a) % 65521;
            }
            [vec![0x78, 0x01], body, (s << 16 | a).to_be_bytes().to_vec()].concat()
        }
        "gzip" => [
            vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255],
            body,
            crate::zip::crc32(data).to_le_bytes().to_vec(),
            (data.len() as u32).to_le_bytes().to_vec(),
        ]
        .concat(),
        _ => return None,
    })
}

