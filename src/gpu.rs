//! Modo GPU: em vez de pintar os pixels aqui, grava os comandos de desenho
//! que a janela executa com WebGL2 (ui/gl.js). A ordem dos campos é a mesma lá.
use std::collections::{HashMap, HashSet};

/// Ids das texturas de letras, longe dos ids das imagens do jogo.
pub const GLYPHS: u32 = 1_000_000;

#[derive(Default)]
pub struct Gpu {
    out: Vec<u8>,
    batch: Vec<u8>,
    batch_count: u32,
    batch_key: (u32, bool),
    state: Vec<u8>,
    /// Textura do próximo desenho (0 = branco) e filtro.
    pub source: u32,
    pub linear: bool,
    pub uploaded: HashSet<u32>,
    pub canvases: HashSet<u32>,
    pub videos: HashSet<u32>,
    pub meshes: HashSet<u32>,
    pub glyphs: HashMap<(usize, u32, char), u32>,
}

impl Gpu {
    fn u8(&mut self, v: u8) {
        self.out.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn f32s(&mut self, v: &[f32]) {
        v.iter().for_each(|x| self.out.extend_from_slice(&x.to_le_bytes()));
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.out.extend_from_slice(s.as_bytes());
    }
    /// Começa um comando (encerrando o lote de triângulos pendente).
    fn begin(&mut self, op: u8) {
        self.flush();
        self.u8(op);
    }
    fn flush(&mut self) {
        if self.batch_count == 0 {
            return;
        }
        let (texture, linear) = self.batch_key;
        self.u8(7);
        self.u32(texture);
        self.u8(linear as u8);
        self.u32(self.batch_count);
        self.out.append(&mut self.batch);
        self.batch_count = 0;
    }

    pub fn texture(&mut self, id: u32, w: u32, h: u32, pixels: &[u8]) {
        self.begin(2);
        self.u32(id);
        self.u32(w);
        self.u32(h);
        self.out.extend_from_slice(pixels);
        self.uploaded.insert(id);
    }
    pub fn canvas(&mut self, id: u32, w: u32, h: u32) {
        self.begin(3);
        self.u32(id);
        self.u32(w);
        self.u32(h);
        self.canvases.insert(id);
        self.uploaded.remove(&id);
        self.videos.remove(&id);
    }
    pub fn free(&mut self, id: u32) {
        if self.uploaded.remove(&id) | self.canvases.remove(&id) | self.videos.remove(&id) {
            self.begin(4);
            self.u32(id);
        }
    }
    pub fn target(&mut self, id: u32) {
        self.begin(5);
        self.u32(id);
    }
    pub fn clear(&mut self, c: [u8; 4]) {
        self.begin(6);
        self.out.extend_from_slice(&c);
    }
    pub fn vertex(&mut self, x: f32, y: f32, u: f32, v: f32, color: [u8; 4]) {
        for f in [x, y, u, v] {
            self.batch.extend_from_slice(&f.to_le_bytes());
        }
        self.batch.extend_from_slice(&color);
        self.batch_count += 1;
    }
    /// Os próximos vértices usam `source`/`linear`.
    pub fn triangles(&mut self, texture: u32) {
        if self.batch_key != (texture, self.linear) || self.batch_count > 30_000 {
            self.flush();
            self.batch_key = (texture, self.linear);
        }
    }
    /// Mistura, recorte, máscara, profundidade, faces e stencil.
    pub fn state(&mut self, state: Vec<u8>) {
        if state != self.state {
            self.begin(8);
            self.out.extend_from_slice(&state);
            self.state = state;
        }
    }
    pub fn shader(&mut self, id: u32, vertex: &str, pixel: &str) {
        self.begin(9);
        self.u32(id);
        self.str(vertex);
        self.str(pixel);
    }
    pub fn use_shader(&mut self, id: u32) {
        self.begin(10);
        self.u32(id);
    }
    /// kind: 1 float/vetor, 2 int/bool, 3 matriz (n = lado).
    pub fn uniform(&mut self, shader: u32, name: &str, kind: u8, n: u8, data: &[f32]) {
        self.begin(11);
        self.u32(shader);
        self.str(name);
        self.u8(kind);
        self.u8(n);
        self.u32(data.len() as u32);
        self.f32s(data);
    }
    pub fn sampler(&mut self, shader: u32, name: &str, texture: u32) {
        self.begin(12);
        self.u32(shader);
        self.str(name);
        self.u32(texture);
    }
    pub fn mesh(&mut self, id: u32, layout: &str, data: &[f32]) {
        self.begin(13);
        self.u32(id);
        self.str(layout);
        self.u32(data.len() as u32);
        self.f32s(data);
        self.meshes.insert(id);
    }
    pub fn draw_mesh(&mut self, mesh: u32, transform: [f32; 6], color: [u8; 4], indices: &[u32]) {
        self.begin(14);
        self.u32(mesh);
        self.u32(self.source);
        self.u8(self.linear as u8);
        self.f32s(&transform);
        self.out.extend_from_slice(&color);
        self.u32(indices.len() as u32);
        indices.iter().for_each(|&i| self.u32(i));
    }
    pub fn clear_stencil(&mut self) {
        self.begin(15);
    }
    pub fn video(&mut self, id: u32, transform: [f32; 6], color: [u8; 4]) {
        self.begin(16);
        self.u32(id);
        self.f32s(&transform);
        self.out.extend_from_slice(&color);
    }
    pub fn free_mesh(&mut self, id: u32) {
        if self.meshes.remove(&id) {
            self.begin(17);
            self.u32(id);
        }
    }

    /// Comandos acumulados, precedidos do tamanho da tela.
    pub fn take(&mut self, w: u32, h: u32) -> Vec<u8> {
        self.flush();
        let mut all = vec![1];
        all.extend_from_slice(&w.to_le_bytes());
        all.extend_from_slice(&h.to_le_bytes());
        all.append(&mut self.out);
        all
    }
}

/// Divide um polígono simples em triângulos (índices), cortando "orelhas".
pub fn triangulate(p: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n < 3 {
        return Vec::new();
    }
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let area: f64 = (0..n).map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1).sum();
    let sign = if area < 0.0 { -1.0 } else { 1.0 };
    let convex = (0..n).all(|i| cross(p[i], p[(i + 1) % n], p[(i + 2) % n]) * sign >= -1e-9);
    if convex || n > 512 {
        return (1..n - 1).map(|i| [0, i, i + 1]).collect();
    }
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
            cross(p[a], p[b], p[c]) * sign > 0.0
                && left.iter().all(|&q| {
                    q == a || q == b || q == c || !(cross(p[a], p[b], p[q]) * sign >= 0.0 && cross(p[b], p[c], p[q]) * sign >= 0.0 && cross(p[c], p[a], p[q]) * sign >= 0.0)
                })
        });
        // polígono que se cruza: desiste da regra e corta qualquer canto
        let i = ear.unwrap_or(0);
        out.push([left[(i + m - 1) % m], left[i], left[(i + 1) % m]]);
        left.remove(i);
    }
    out.push([left[0], left[1], left[2]]);
    out
}
