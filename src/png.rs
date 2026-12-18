//! Decodificador PNG: todos os tipos de cor, 1 a 16 bits, com ou sem Adam7.
use crate::gfx::Image;
use crate::zip::crc32;
use crate::zlib::zlib;

pub const MAX_PIXELS: usize = 4096 * 4096;

pub fn decode(data: &[u8]) -> Result<Image, String> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("não é um PNG".into());
    }
    let (mut pos, mut ihdr, mut palette, mut trns, mut idat) = (8, None, Vec::new(), Vec::new(), Vec::new());
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body = data.get(pos + 8..(pos + 8).saturating_add(len)).ok_or("PNG truncado")?;
        match kind {
            b"IHDR" if len == 13 => ihdr = Some(body),
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => trns = body.to_vec(),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        pos += len + 12;
    }
    let h = ihdr.ok_or("PNG sem IHDR")?;
    let width = u32::from_be_bytes(h[0..4].try_into().unwrap()) as usize;
    let height = u32::from_be_bytes(h[4..8].try_into().unwrap()) as usize;
    let (depth, color, interlace) = (h[8] as usize, h[9], h[12]);
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PIXELS {
        return Err("tamanho de PNG não suportado".into());
    }
    let channels = match (color, depth) {
        (0, 1 | 2 | 4 | 8 | 16) => 1,
        (2, 8 | 16) => 3,
        (3, 1 | 2 | 4 | 8) => 1,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return Err("formato de PNG inválido".into()),
    };
    let raw = zlib(&idat, (width * height) * 9 + height * 8 + 1024)?;
    let mut img = Image::new(width as u32, height as u32);
    // (x inicial, y inicial, passo x, passo y)
    let passes: &[(usize, usize, usize, usize)] = if interlace == 1 {
        &[(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]
    } else {
        &[(0, 0, 1, 1)]
    };
    let bpp = (channels * depth).div_ceil(8);
    let mut at = 0;
    for &(x0, y0, dx, dy) in passes {
        let pw = width.saturating_sub(x0).div_ceil(dx);
        let ph = height.saturating_sub(y0).div_ceil(dy);
        if pw == 0 || ph == 0 {
            continue;
        }
        let stride = (pw * channels * depth).div_ceil(8);
        let mut prev = vec![0u8; stride];
        for row in 0..ph {
            let line = raw.get(at..at + stride + 1).ok_or("PNG incompleto")?;
            at += stride + 1;
            let mut cur = line[1..].to_vec();
            for i in 0..stride {
                let a = if i >= bpp { cur[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                let add = match line[0] {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    4 => paeth(a, b, c),
                    _ => return Err("filtro PNG inválido".into()),
                };
                cur[i] = cur[i].wrapping_add(add);
            }
            for col in 0..pw {
                let sample = |ch: usize| -> u16 {
                    let n = col * channels + ch;
                    match depth {
                        16 => u16::from_be_bytes([cur[n * 2], cur[n * 2 + 1]]),
                        8 => cur[n] as u16,
                        d => ((cur[n * d / 8] >> (8 - d - (n * d) % 8)) & ((1 << d) - 1)) as u16,
                    }
                };
                let to8 = |v: u16| match depth {
                    16 => (v >> 8) as u8,
                    8 => v as u8,
                    d => (v as u32 * 255 / ((1 << d) - 1)) as u8,
                };
                let key = |i: usize| trns.get(i * 2..i * 2 + 2).map(|k| u16::from_be_bytes([k[0], k[1]]));
                let px = match color {
                    0 => {
                        let v = sample(0);
                        let g = to8(v);
                        [g, g, g, if key(0) == Some(v) { 0 } else { 255 }]
                    }
                    2 => {
                        let v = [sample(0), sample(1), sample(2)];
                        let clear = (0..3).all(|i| key(i) == Some(v[i]));
                        [to8(v[0]), to8(v[1]), to8(v[2]), if clear { 0 } else { 255 }]
                    }
                    3 => {
                        let i = sample(0) as usize;
                        let rgb = palette.get(i * 3..i * 3 + 3).ok_or("paleta inválida")?;
                        [rgb[0], rgb[1], rgb[2], trns.get(i).copied().unwrap_or(255)]
                    }
                    4 => {
                        let g = to8(sample(0));
                        [g, g, g, to8(sample(1))]
                    }
                    _ => [to8(sample(0)), to8(sample(1)), to8(sample(2)), to8(sample(3))],
                };
                img.set(x0 + col * dx, y0 + row * dy, px);
            }
            prev = cur;
        }
    }
    Ok(img)
}

/// Codifica RGBA em PNG (zlib sem compressão).
pub fn encode(img: &Image) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in img.pixels.chunks(img.w as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let count = raw.chunks(65535).count();
    for (i, block) in raw.chunks(65535).enumerate() {
        z.push((i + 1 == count) as u8);
        z.extend((block.len() as u16).to_le_bytes());
        z.extend((!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &v| {
        let a = (a + v as u32) % 65521;
        (a, (b + a) % 65521)
    });
    z.extend(((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend(img.w.to_be_bytes());
    ihdr.extend(img.h.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", ihdr), (b"IDAT", z), (b"IEND", Vec::new())] {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    }
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}
