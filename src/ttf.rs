//! Fontes TrueType (contornos "glyf"): leitura e rasterização com suavização.
use crate::gfx::Image;
use std::collections::HashMap;

pub struct Glyph {
    pub image: Image,
    pub left: f64,
    pub top: f64,
    pub advance: f64,
}

pub struct Font {
    data: Vec<u8>,
    tables: HashMap<[u8; 4], usize>,
    units: f64,
    ascent: f64,
    descent: f64,
    long_loca: bool,
    metrics: usize,
    cache: HashMap<(char, u32), std::rc::Rc<Glyph>>,
    /// fonte de imagem (`newImageFont`): glifos recortados e altura da linha
    bitmap: Option<(HashMap<char, std::rc::Rc<Glyph>>, f64)>,
}

type Contour = Vec<(f64, f64)>;

impl Font {
    fn u16(&self, i: usize) -> u16 {
        self.data.get(i..i + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
    }
    fn i16(&self, i: usize) -> i16 {
        self.u16(i) as i16
    }
    fn u32(&self, i: usize) -> u32 {
        (self.u16(i) as u32) << 16 | self.u16(i + 2) as u32
    }
    fn table(&self, name: &[u8; 4]) -> usize {
        self.tables.get(name).copied().unwrap_or(self.data.len())
    }

    pub fn new(data: Vec<u8>) -> Result<Font, String> {
        let mut f = Font {
            data,
            tables: HashMap::new(),
            units: 1.0,
            ascent: 0.0,
            descent: 0.0,
            long_loca: false,
            metrics: 0,
            cache: HashMap::new(),
            bitmap: None,
        };
        for i in 0..f.u16(4) as usize {
            let at = 12 + i * 16;
            if let Some(tag) = f.data.get(at..at + 4).and_then(|t| t.try_into().ok()) {
                let offset = f.u32(at + 8) as usize;
                f.tables.insert(tag, offset);
            }
        }
        for t in [b"head", b"hhea", b"hmtx", b"loca", b"glyf", b"cmap"] {
            if !f.tables.contains_key(t) {
                return Err("fonte não suportada (use um .ttf TrueType)".into());
            }
        }
        let (head, hhea) = (f.table(b"head"), f.table(b"hhea"));
        f.units = f.u16(head + 18).max(16) as f64;
        f.long_loca = f.u16(head + 50) == 1;
        f.ascent = f.i16(hhea + 4) as f64;
        f.descent = -(f.i16(hhea + 6) as f64);
        f.metrics = f.u16(hhea + 34).max(1) as usize;
        Ok(f)
    }

    /// Fonte de imagem do LÖVE: a cor do primeiro pixel separa os caracteres.
    pub fn image(img: &Image, glyphs: &str, spacing: f64) -> Result<Font, String> {
        let (w, h) = (img.w as usize, img.h as usize);
        if w == 0 || h == 0 || h > 512 {
            return Err("imagem da fonte com tamanho inválido".into());
        }
        let pixel = |x: usize| &img.pixels[x * 4..x * 4 + 4];
        let separator = pixel(0).to_vec();
        let mut map = HashMap::new();
        let mut x = 0;
        for c in glyphs.chars().take(4000) {
            while x < w && pixel(x) == &separator[..] {
                x += 1;
            }
            let start = x;
            while x < w && pixel(x) != &separator[..] {
                x += 1;
            }
            if x == start {
                return Err(format!("a imagem tem menos caracteres que a lista (parou em '{c}')"));
            }
            let mut image = Image::new((x - start) as u32, h as u32);
            for y in 0..h {
                let row = (y * w + start) * 4;
                let out = y * (x - start) * 4;
                image.pixels[out..out + (x - start) * 4].copy_from_slice(&img.pixels[row..row + (x - start) * 4]);
            }
            let advance = (x - start) as f64 + spacing;
            map.insert(c, std::rc::Rc::new(Glyph { image, left: 0.0, top: 0.0, advance }));
        }
        Ok(Font {
            data: Vec::new(),
            tables: HashMap::new(),
            units: 1.0,
            ascent: 0.0,
            descent: 0.0,
            long_loca: false,
            metrics: 1,
            cache: HashMap::new(),
            bitmap: Some((map, h as f64)),
        })
    }
    pub fn is_bitmap(&self) -> bool {
        self.bitmap.is_some()
    }

    /// Pixels por unidade para um "size" (altura da linha, como no LÖVE).
    fn scale(&self, size: u32) -> f64 {
        size as f64 / self.units
    }
    pub fn height(&self, size: u32) -> f64 {
        if let Some((_, line)) = &self.bitmap {
            return *line;
        }
        ((self.ascent + self.descent) * self.scale(size)).ceil()
    }
    pub fn ascent(&self, size: u32) -> f64 {
        (self.ascent * self.scale(size)).round()
    }

    fn glyph_index(&self, c: char) -> usize {
        let (cmap, code) = (self.table(b"cmap"), c as u32);
        let mut best = None;
        for i in 0..self.u16(cmap + 2) as usize {
            let sub = cmap + self.u32(cmap + 8 + i * 8) as usize;
            match self.u16(sub) {
                12 => best = Some((12, sub)),
                4 if best.map_or(true, |b: (u16, usize)| b.0 != 12) => best = Some((4, sub)),
                _ => {}
            }
        }
        match best {
            Some((12, s)) => {
                for i in 0..(self.u32(s + 12) as usize).min(20_000) {
                    let g = s + 16 + i * 12;
                    if (self.u32(g)..=self.u32(g + 4)).contains(&code) {
                        return (self.u32(g + 8) + code - self.u32(g)) as usize;
                    }
                }
                0
            }
            Some((_, s)) if code <= 0xffff => {
                let segs = self.u16(s + 6) as usize / 2;
                for i in 0..segs {
                    let end = self.u16(s + 14 + i * 2) as u32;
                    let start = self.u16(s + 16 + segs * 2 + i * 2) as u32;
                    if code > end || code < start {
                        continue;
                    }
                    let delta = self.u16(s + 16 + segs * 4 + i * 2) as u32;
                    let at = s + 16 + segs * 6 + i * 2;
                    let range = self.u16(at) as usize;
                    if range == 0 {
                        return ((code + delta) & 0xffff) as usize;
                    }
                    let g = self.u16(at + range + (code - start) as usize * 2) as u32;
                    return if g == 0 { 0 } else { ((g + delta) & 0xffff) as usize };
                }
                0
            }
            _ => 0,
        }
    }

    fn advance(&self, glyph: usize) -> f64 {
        self.u16(self.table(b"hmtx") + glyph.min(self.metrics - 1) * 4) as f64
    }

    pub fn width(&self, text: &str, size: u32) -> f64 {
        if let Some((map, _)) = &self.bitmap {
            return text.chars().filter_map(|c| map.get(&c)).map(|g| g.advance).sum();
        }
        let s = self.scale(size);
        text.chars().map(|c| (self.advance(self.glyph_index(c)) * s).round()).sum()
    }

    /// Contornos em unidades da fonte, com as curvas já achatadas.
    fn outline(&self, glyph: usize, depth: u8, out: &mut Vec<Contour>) {
        let (loca, glyf) = (self.table(b"loca"), self.table(b"glyf"));
        let (a, b) = if self.long_loca {
            (self.u32(loca + glyph * 4) as usize, self.u32(loca + glyph * 4 + 4) as usize)
        } else {
            (self.u16(loca + glyph * 2) as usize * 2, self.u16(loca + glyph * 2 + 2) as usize * 2)
        };
        if b <= a || depth > 4 || out.len() > 256 {
            return;
        }
        let g = glyf + a;
        let n = self.i16(g);
        if n < 0 {
            // glifo composto (ex.: letras acentuadas)
            let mut at = g + 10;
            for _ in 0..16 {
                let (flags, child) = (self.u16(at), self.u16(at + 2) as usize);
                at += 4;
                let (dx, dy) = if flags & 1 != 0 {
                    at += 4;
                    (self.i16(at - 4) as f64, self.i16(at - 2) as f64)
                } else {
                    at += 2;
                    let w = self.u16(at - 2);
                    ((w >> 8) as i8 as f64, w as u8 as i8 as f64)
                };
                let (dx, dy) = if flags & 2 != 0 { (dx, dy) } else { (0.0, 0.0) };
                let fixed = |i: usize| self.i16(i) as f64 / 16384.0;
                let mut m = [1.0, 0.0, 0.0, 1.0];
                if flags & 8 != 0 {
                    m = [fixed(at), 0.0, 0.0, fixed(at)];
                    at += 2;
                } else if flags & 64 != 0 {
                    m = [fixed(at), 0.0, 0.0, fixed(at + 2)];
                    at += 4;
                } else if flags & 128 != 0 {
                    m = [fixed(at), fixed(at + 2), fixed(at + 4), fixed(at + 6)];
                    at += 8;
                }
                let start = out.len();
                self.outline(child, depth + 1, out);
                for c in &mut out[start..] {
                    for p in c {
                        *p = (m[0] * p.0 + m[2] * p.1 + dx, m[1] * p.0 + m[3] * p.1 + dy);
                    }
                }
                if flags & 32 == 0 {
                    break;
                }
            }
            return;
        }
        let ends: Vec<usize> = (0..n as usize).map(|i| self.u16(g + 10 + i * 2) as usize).collect();
        let Some(&last) = ends.last() else { return };
        let count = last + 1;
        let mut at = g + 10 + n as usize * 2;
        at += 2 + self.u16(at) as usize;
        let byte = |i: usize| self.data.get(i).copied().unwrap_or(0);
        let mut flags = Vec::with_capacity(count);
        while flags.len() < count {
            let f = byte(at);
            at += 1;
            flags.push(f);
            if f & 8 != 0 {
                for _ in 0..byte(at) {
                    flags.push(f);
                }
                at += 1;
            }
        }
        flags.truncate(count);
        let mut coords = |short: u8, same: u8| {
            let mut v = 0i32;
            flags
                .iter()
                .map(|&f| {
                    if f & short != 0 {
                        let d = byte(at) as i32;
                        at += 1;
                        v += if f & same != 0 { d } else { -d };
                    } else if f & same == 0 {
                        v += self.i16(at) as i32;
                        at += 2;
                    }
                    v as f64
                })
                .collect::<Vec<f64>>()
        };
        let xs = coords(2, 16);
        let ys = coords(4, 32);
        let mut start = 0;
        for &end in &ends {
            if end < start || end >= count {
                break;
            }
            let pts: Vec<(f64, f64, bool)> = (start..=end).map(|i| (xs[i], ys[i], flags[i] & 1 != 0)).collect();
            start = end + 1;
            out.push(flatten(&pts));
        }
    }

    pub fn glyph(&mut self, c: char, size: u32) -> std::rc::Rc<Glyph> {
        if let Some((map, _)) = &self.bitmap {
            return map.get(&c).cloned().unwrap_or_else(|| {
                std::rc::Rc::new(Glyph { image: Image::new(0, 0), left: 0.0, top: 0.0, advance: 0.0 })
            });
        }
        if let Some(g) = self.cache.get(&(c, size)) {
            return g.clone();
        }
        let index = self.glyph_index(c);
        let mut contours = Vec::new();
        self.outline(index, 0, &mut contours);
        let s = self.scale(size);
        for c in &mut contours {
            for p in c {
                *p = (p.0 * s, -p.1 * s); // y passa a crescer para baixo
            }
        }
        let glyph = std::rc::Rc::new(rasterize(&contours, (self.advance(index) * s).round()));
        if self.cache.len() > 4000 {
            self.cache.clear();
        }
        self.cache.insert((c, size), glyph.clone());
        glyph
    }
}

/// Converte os pontos (com controles quadráticos) num polígono.
fn flatten(pts: &[(f64, f64, bool)]) -> Contour {
    let n = pts.len();
    let mut out = Vec::new();
    if n < 2 {
        return out;
    }
    let mid = |a: (f64, f64, bool), b: (f64, f64, bool)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let first = pts.iter().position(|p| p.2);
    let (begin, offset) = match first {
        Some(i) => ((pts[i].0, pts[i].1), i + 1),
        None => (mid(pts[0], pts[n - 1]), 0),
    };
    let mut current = begin;
    let mut control: Option<(f64, f64, bool)> = None;
    out.push(begin);
    let steps = if first.is_some() { n } else { n + 1 };
    for k in 0..steps {
        let p = if k < n { pts[(offset + k) % n] } else { (begin.0, begin.1, true) };
        let target = match (control, p.2) {
            (None, true) => (p.0, p.1),
            (None, false) => {
                control = Some(p);
                continue;
            }
            (Some(_), true) => (p.0, p.1),
            (Some(c), false) => mid(c, p),
        };
        if let Some(c) = control {
            for i in 1..=8 {
                let t = i as f64 / 8.0;
                let u = 1.0 - t;
                out.push((
                    u * u * current.0 + 2.0 * u * t * c.0 + t * t * target.0,
                    u * u * current.1 + 2.0 * u * t * c.1 + t * t * target.1,
                ));
            }
        } else {
            out.push(target);
        }
        current = target;
        control = (!p.2).then_some(p);
    }
    out
}

/// Cobertura por 4 sublinhas, com fração exata na horizontal (regra "non-zero").
fn rasterize(contours: &[Contour], advance: f64) -> Glyph {
    let all = || contours.iter().flatten();
    let min = all().fold((f64::MAX, f64::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
    let max = all().fold((f64::MIN, f64::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
    if min.0 > max.0 {
        return Glyph { image: Image::new(1, 1), left: 0.0, top: 0.0, advance };
    }
    let (left, top) = (min.0.floor(), min.1.floor());
    let w = ((max.0.ceil() - left) as u32).clamp(1, 1024);
    let h = ((max.1.ceil() - top) as u32).clamp(1, 1024);
    let mut image = Image::new(w, h);
    let mut row = vec![0.0f64; w as usize];
    let mut hits = Vec::new();
    for y in 0..h {
        row.fill(0.0);
        for sub in 0..4 {
            let cy = top + y as f64 + (sub as f64 + 0.5) / 4.0;
            hits.clear();
            for c in contours {
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    if (a.1 <= cy) != (b.1 <= cy) {
                        let x = a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0) - left;
                        hits.push((x, if b.1 > a.1 { 1 } else { -1 }));
                    }
                }
            }
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0;
            for pair in hits.windows(2) {
                wind += pair[0].1;
                if wind != 0 {
                    let (x0, x1) = (pair[0].0.max(0.0), pair[1].0.min(w as f64));
                    let mut x = x0.floor();
                    while x < x1 {
                        row[x as usize] += (x1.min(x + 1.0) - x0.max(x)) / 4.0;
                        x += 1.0;
                    }
                }
            }
        }
        for (x, &cov) in row.iter().enumerate() {
            image.set(x, y as usize, [255, 255, 255, (cov.clamp(0.0, 1.0) * 255.0).round() as u8]);
        }
    }
    Glyph { image, left, top, advance }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonte_embutida_desenha_letras_acentuadas() {
        let mut f = Font::new(include_bytes!("../fonts/DejaVuSans.ttf").to_vec()).unwrap();
        for c in ['A', 'ç', 'é', 'Ã', '€'] {
            let g = f.glyph(c, 32);
            assert!(g.image.pixels.chunks(4).any(|p| p[3] == 255), "{c}");
        }
        assert!(f.width("WWW", 20) > f.width("iii", 20));
        assert!(Font::new(vec![1, 2, 3]).is_err());
    }
}
