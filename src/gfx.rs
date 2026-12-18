//! Renderizador 2D por software: formas, imagens, texto, canvas, recorte e mistura.

use crate::gpu::{self, Gpu};
use crate::shader::{Shader, Vertex};
use std::cell::RefCell;
use std::rc::Rc;

pub const MAX_SIDE: u32 = 2048;

#[derive(Clone, Copy)]
pub struct Transform(pub [f64; 6]); // x' = a*x + c*y + e ; y' = b*x + d*y + f

impl Transform {
    pub const ID: Transform = Transform([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
    pub fn mul(&self, o: Transform) -> Transform {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = o.0;
        Transform([a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f])
    }
    pub fn inverse(&self) -> Option<Transform> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if !det.is_normal() {
            return None;
        }
        Some(Transform([d / det, -b / det, -c / det, a / det, (c * f - d * e) / det, (b * e - a * f) / det]))
    }
    pub fn translate(x: f64, y: f64) -> Transform {
        Transform([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn scale(x: f64, y: f64) -> Transform {
        Transform([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    pub fn rotate(r: f64) -> Transform {
        let (s, c) = r.sin_cos();
        Transform([c, s, -s, c, 0.0, 0.0])
    }
    pub fn shear(x: f64, y: f64) -> Transform {
        Transform([1.0, y, x, 1.0, 0.0, 0.0])
    }
}

/// Imagem RGBA (alfa não pré-multiplicado).
#[derive(Clone)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<u8>,
}

impl Image {
    pub fn new(w: u32, h: u32) -> Image {
        Image { w, h, pixels: vec![0; w as usize * h as usize * 4] }
    }
    pub fn set(&mut self, x: usize, y: usize, c: [u8; 4]) {
        let i = (y * self.w as usize + x) * 4;
        self.pixels[i..i + 4].copy_from_slice(&c);
    }
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.w as usize + x as usize) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Blend {
    Alpha,
    Add,
    Multiply,
    Replace,
}

#[inline]
fn blend(dst: &mut [u8], src: [u8; 4], mode: Blend) {
    let sa = src[3] as u32;
    match mode {
        Blend::Replace => dst.copy_from_slice(&src),
        _ if sa == 0 => {}
        Blend::Alpha if sa == 255 => dst.copy_from_slice(&src),
        Blend::Alpha => {
            let da = dst[3] as u32;
            let under = da * (255 - sa) / 255;
            let out = sa + under;
            for i in 0..3 {
                dst[i] = ((src[i] as u32 * sa + dst[i] as u32 * under) / out) as u8;
            }
            dst[3] = out as u8;
        }
        Blend::Add => {
            for i in 0..3 {
                dst[i] = (dst[i] as u32 + src[i] as u32 * sa / 255).min(255) as u8;
            }
        }
        Blend::Multiply => {
            for i in 0..3 {
                dst[i] = (dst[i] as u32 * src[i] as u32 / 255) as u8;
            }
        }
    }
}

/// Vértices de um Mesh do jogo: `stride` números por vértice, na ordem dos atributos.
pub struct Mesh {
    pub attributes: Vec<(String, usize)>,
    pub stride: usize,
    pub data: Vec<f32>,
}

fn depth_pass(mode: u8, new: f32, old: f32) -> bool {
    match mode {
        1 => new < old,
        2 => new <= old,
        3 => new == old,
        4 => new >= old,
        5 => new > old,
        6 => new != old,
        7 => false,
        _ => true,
    }
}

/// Lê a textura em (u, v) de 0 a 1.
fn sample(img: &Image, u: f32, v: f32, linear: bool) -> [u8; 4] {
    let at = |x: f32, y: f32| img.get((x.max(0.0) as u32).min(img.w - 1), (y.max(0.0) as u32).min(img.h - 1));
    let (x, y) = (u * img.w as f32, v * img.h as f32);
    if !linear {
        return at(x, y);
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let s = [at(x, y), at(x + 1.0, y), at(x, y + 1.0), at(x + 1.0, y + 1.0)];
    let w = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    [0, 1, 2, 3].map(|k| (s[0][k] as f32 * w[0] + s[1][k] as f32 * w[1] + s[2][k] as f32 * w[2] + s[3][k] as f32 * w[3] + 0.5) as u8)
}

pub struct Canvas {
    /// Presente no modo GPU: os desenhos viram comandos em vez de pixels.
    pub gpu: Option<Box<Gpu>>,
    /// Enquanto grava o stencil: o valor.
    /// Superfície onde se desenha: a tela ou um canvas do jogo.
    pub target: Image,
    pub color: [u8; 4],
    pub background: [u8; 4],
    pub blend: Blend,
    pub shader: Option<Rc<RefCell<Shader>>>,
    /// Canais (r, g, b, a) que o desenho pode alterar.
    pub mask: [bool; 4],
    pub scissor: Option<[i64; 4]>,
    pub transform: Transform,
    pub stack: Vec<Transform>,
    pub stencil: Vec<u8>,
    /// Profundidade do alvo atual (menor = mais perto).
    pub depth: Vec<f32>,
    /// Comparação (0 = desligado, ver depth_pass) e se grava.
    pub depth_mode: (u8, bool),
    /// Faces descartadas: 0 nenhuma, 1 as de trás, 2 as da frente.
    pub cull: u8,
    /// Enquanto desenha no stencil: valor gravado (a cor não muda).
    pub stencil_write: Option<u8>,
    /// Só desenha onde `stencil <cmp> valor` for verdadeiro.
    pub stencil_test: Option<(u8, u8)>,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Canvas {
        let mut c = Canvas {
            gpu: None,
            target: Image::new(w.clamp(16, MAX_SIDE), h.clamp(16, MAX_SIDE)),
            color: [255; 4],
            background: [0, 0, 0, 255],
            blend: Blend::Alpha,
            shader: None,
            mask: [true; 4],
            scissor: None,
            transform: Transform::ID,
            stack: Vec::new(),
            stencil: Vec::new(),
            depth: Vec::new(),
            depth_mode: (0, false),
            cull: 0,
            stencil_write: None,
            stencil_test: None,
        };
        c.clear(c.background);
        c
    }

    /// Área visível (x0, y0, x1, y1) depois do recorte.
    fn bounds(&self) -> (i64, i64, i64, i64) {
        let (w, h) = (self.target.w as i64, self.target.h as i64);
        match self.scissor {
            Some([x, y, sw, sh]) => (x.clamp(0, w), y.clamp(0, h), x.saturating_add(sw).clamp(0, w), y.saturating_add(sh).clamp(0, h)),
            None => (0, 0, w, h),
        }
    }

    /// Envia o estado atual antes de um desenho na GPU.
    fn gpu_state(&mut self) {
        let blend = match self.blend {
            Blend::Alpha => 0,
            Blend::Add => 1,
            Blend::Multiply => 2,
            Blend::Replace => 3,
        };
        let mut s = vec![blend, self.scissor.is_some() as u8];
        for v in self.scissor.unwrap_or([0; 4]) {
            s.extend_from_slice(&(v.clamp(-100_000, 100_000) as i32).to_le_bytes());
        }
        let mask = (0..4).fold(0, |m, i| m | (self.mask[i] as u8) << i);
        let stencil = match (self.stencil_write, self.stencil_test) {
            (Some(v), _) => [1, 0, v],
            (None, Some((cmp, v))) => [2, cmp, v],
            _ => [0; 3],
        };
        s.extend_from_slice(&[mask, self.depth_mode.0, self.depth_mode.1 as u8, self.cull]);
        s.extend_from_slice(&stencil);
        if let Some(g) = &mut self.gpu {
            g.state(s);
        }
    }

    /// Triângulos em coordenadas de tela: (x, y, u, v, cor).
    fn gpu_triangles(&mut self, texture: u32, vertices: &[(f64, f64, f32, f32, [u8; 4])]) {
        self.gpu_state();
        if let Some(g) = &mut self.gpu {
            g.triangles(texture);
            for &(x, y, u, v, c) in vertices {
                g.vertex(x as f32, y as f32, u, v, c);
            }
        }
    }

    pub fn clear(&mut self, c: [u8; 4]) {
        if self.gpu.is_some() {
            self.gpu_state();
            self.gpu.as_mut().unwrap().clear(c);
            return;
        }
        let (x0, y0, x1, y1) = self.bounds();
        for y in y0..y1 {
            let row = (y * self.target.w as i64) as usize;
            for p in self.target.pixels[(row + x0 as usize) * 4..(row + x1.max(x0) as usize) * 4].chunks_exact_mut(4) {
                p.copy_from_slice(&c);
            }
        }
    }

    fn pixel_shader(&self) -> bool {
        self.shader.as_ref().is_some_and(|s| s.borrow().has_pixel())
    }

    /// Grava um pixel respeitando stencil e modo de mistura.
    #[inline]
    fn put(&mut self, x: i64, y: i64, c: [u8; 4]) {
        self.shade(x, y, c, None, (0.0, 0.0));
    }

    /// Passa o pixel pelo shader ativo (se houver) e grava.
    fn shade(&mut self, x: i64, y: i64, c: [u8; 4], texture: Option<&Image>, tc: (f32, f32)) {
        let c = match self.shader.as_ref().filter(|s| s.borrow().has_pixel()) {
            Some(s) => match s.borrow_mut().run(c, texture, tc, (x as f32 + 0.5, y as f32 + 0.5)) {
                Some(c) => c,
                None => return,
            },
            None => c,
        };
        self.write(x, y, c);
    }

    fn write(&mut self, x: i64, y: i64, c: [u8; 4]) {
        let i = (y * self.target.w as i64 + x) as usize;
        if let Some(v) = self.stencil_write {
            if c[3] > 0 {
                if let Some(s) = self.stencil.get_mut(i) {
                    *s = v;
                }
            }
            return;
        }
        if let Some((cmp, v)) = self.stencil_test {
            let s = self.stencil.get(i).copied().unwrap_or(0);
            let pass = match cmp {
                1 => s == v,
                2 => s != v,
                3 => s > v,
                4 => s >= v,
                5 => s < v,
                6 => s <= v,
                _ => true,
            };
            if !pass {
                return;
            }
        }
        let dst = &mut self.target.pixels[i * 4..i * 4 + 4];
        if self.mask == [true; 4] {
            blend(dst, c, self.blend);
        } else {
            let old: [u8; 4] = [dst[0], dst[1], dst[2], dst[3]];
            blend(dst, c, self.blend);
            for k in 0..4 {
                if !self.mask[k] {
                    dst[k] = old[k];
                }
            }
        }
    }

    pub fn clear_stencil(&mut self) {
        if let Some(g) = &mut self.gpu {
            g.clear_stencil();
        }
        self.stencil.clear();
        self.stencil.resize((self.target.w * self.target.h) as usize, 0);
    }

    /// Triângulo (coordenadas locais) com cor e textura por vértice: [x, y, u, v, r, g, b, a].
    pub fn triangle(&mut self, v: [[f64; 8]; 3], texture: Option<&Image>) {
        if let Some(source) = self.gpu.as_ref().map(|g| g.source) {
            let tint = self.color;
            let out: Vec<_> = v
                .iter()
                .map(|v| {
                    let (x, y) = self.transform.apply(v[0], v[1]);
                    let c = [0, 1, 2, 3].map(|i| (v[4 + i].clamp(0.0, 1.0) * tint[i] as f64).round() as u8);
                    (x, y, v[2] as f32, v[3] as f32, c)
                })
                .collect();
            self.gpu_triangles(source, &out);
            return;
        }
        let p: Vec<(f64, f64)> = v.iter().map(|v| self.transform.apply(v[0], v[1])).collect();
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
        if !area.is_normal() || p.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
            return;
        }
        let (bx0, by0, bx1, by1) = self.bounds();
        let x0 = (p.iter().fold(f64::MAX, |m, p| m.min(p.0)).floor() as i64).max(bx0);
        let x1 = (p.iter().fold(f64::MIN, |m, p| m.max(p.0)).ceil() as i64).min(bx1);
        let y0 = (p.iter().fold(f64::MAX, |m, p| m.min(p.1)).floor() as i64).max(by0);
        let y1 = (p.iter().fold(f64::MIN, |m, p| m.max(p.1)).ceil() as i64).min(by1);
        let tint = self.color;
        for y in y0..y1 {
            for x in x0..x1 {
                let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                let edge = |a: (f64, f64), b: (f64, f64)| ((b.0 - a.0) * (cy - a.1) - (b.1 - a.1) * (cx - a.0)) / area;
                let w = [edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1])];
                if w.iter().any(|&w| w < -1e-9) {
                    continue;
                }
                let mix = |k: usize| w[0] * v[0][k] + w[1] * v[1][k] + w[2] * v[2][k];
                let texel = texture.map_or([255; 4], |t| {
                    let tx = (mix(2) * t.w as f64).clamp(0.0, t.w as f64 - 1.0);
                    let ty = (mix(3) * t.h as f64).clamp(0.0, t.h as f64 - 1.0);
                    t.get(tx as u32, ty as u32)
                });
                let mut c = [0u8; 4];
                let shaded = self.pixel_shader();
                for i in 0..4 {
                    // com shader, quem lê a textura é o próprio shader
                    let t = if shaded { 255 } else { texel[i] };
                    c[i] = (t as f64 * mix(4 + i).clamp(0.0, 1.0) * tint[i] as f64 / 255.0).round() as u8;
                }
                self.shade(x, y, c, texture, (mix(2) as f32, mix(3) as f32));
            }
        }
    }

    /// Malha passando pelo shader de vértice, com recorte no plano próximo,
    /// interpolação com perspectiva e buffer de profundidade.
    pub fn mesh(&mut self, mesh: &Mesh, indices: &[u32], texture: Option<&Image>, linear: bool, local: Transform, to_canvas: bool) {
        let Some(shader) = self.shader.clone() else { return };
        let (w, h) = (self.target.w as f32, self.target.h as f32);
        if self.depth.len() != (self.target.w * self.target.h) as usize {
            self.clear_depth();
        }
        // como no LÖVE, o que é desenhado num canvas fica de cabeça para baixo nas coordenadas normalizadas
        let flip = if to_canvas { 1.0 } else { -1.0 };
        let [a, b, c, d, e, f] = self.transform.mul(local).0.map(|v| v as f32);
        let transform = [a, c, 0.0, e, b, d, 0.0, f, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let projection = [2.0 / w, 0.0, 0.0, -1.0, 0.0, flip * 2.0 / h, 0.0, -flip, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut both = [0.0; 16];
        for r in 0..4 {
            for k in 0..4 {
                both[r * 4 + k] = (0..4).map(|i| projection[r * 4 + i] * transform[i * 4 + k]).sum();
            }
        }
        shader.borrow_mut().set_transform(projection, transform, both);
        let constant = self.color.map(|v| v as f32 / 255.0);
        let count = mesh.data.len() / mesh.stride.max(1);
        let mut cache: Vec<Option<Rc<Vertex>>> = (0..count).map(|_| None).collect();
        let mut run = |i: usize| -> Option<Rc<Vertex>> {
            let slot = cache.get_mut(i)?;
            if slot.is_none() {
                let row = &mesh.data[i * mesh.stride..(i + 1) * mesh.stride];
                let mut at = 0;
                let attributes = mesh.attributes.iter().map(|(name, n)| {
                    let values = &row[at..at + n];
                    at += n;
                    (name.as_str(), values)
                });
                *slot = shader.borrow_mut().vertex(attributes, constant).map(Rc::new);
            }
            slot.clone()
        };
        for tri in indices.chunks_exact(3).take(200_000) {
            let (Some(a), Some(b), Some(c)) = (run(tri[0] as usize), run(tri[1] as usize), run(tri[2] as usize)) else { continue };
            // recorta contra o plano próximo (z >= -w)
            let input = [a, b, c];
            let mut polygon: Vec<(Vertex, f32)> = Vec::with_capacity(4);
            let near = |v: &Vertex| v.position[2] + v.position[3];
            for i in 0..3 {
                let (p, q) = (&input[i], &input[(i + 1) % 3]);
                let (dp, dq) = (near(p), near(q));
                if dp > 0.0 {
                    polygon.push((Vertex { position: p.position, varyings: p.varyings.clone() }, dp));
                }
                if (dp > 0.0) != (dq > 0.0) {
                    let t = dp / (dp - dq);
                    let mix = |x: f32, y: f32| x + (y - x) * t;
                    polygon.push((
                        Vertex {
                            position: [0, 1, 2, 3].map(|k| mix(p.position[k], q.position[k])),
                            varyings: p.varyings.iter().zip(&q.varyings).map(|(&x, &y)| mix(x, y)).collect(),
                        },
                        0.0,
                    ));
                }
            }
            let screen: Vec<(f32, f32, f32, f32)> = polygon
                .iter()
                .map(|(v, _)| {
                    let inv = 1.0 / v.position[3].max(1e-6);
                    let x = (v.position[0] * inv + 1.0) * 0.5 * w;
                    let y = (1.0 + flip * v.position[1] * inv) * 0.5 * h;
                    (x, y, v.position[2] * inv, inv)
                })
                .collect();
            for i in 1..polygon.len().saturating_sub(1) {
                self.raster([&polygon[0].0, &polygon[i].0, &polygon[i + 1].0], [screen[0], screen[i], screen[i + 1]], texture, linear);
            }
        }
    }

    pub fn gpu_mesh(&mut self, id: u32, layout: &str, mesh: &Mesh, indices: &[u32], linear: bool, local: Transform) {
        self.gpu_state();
        let t = self.transform.mul(local).0.map(|v| v as f32);
        let color = self.color;
        let count = (mesh.data.len() / mesh.stride.max(1)) as u32;
        if let Some(g) = &mut self.gpu {
            if !g.meshes.contains(&id) {
                g.mesh(id, layout, &mesh.data);
            }
            if indices.iter().all(|&i| i < count) {
                g.linear = linear;
                g.draw_mesh(id, t, color, indices);
            }
        }
    }

    /// `p`: (x, y, z, 1/w) de cada vértice na tela.
    fn raster(&mut self, v: [&Vertex; 3], mut p: [(f32, f32, f32, f32); 3], texture: Option<&Image>, linear: bool) {
        if p.iter().any(|p| !(p.0.is_finite() && p.1.is_finite() && p.2.is_finite())) {
            return;
        }
        let mut v = v;
        let mut area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
        // com y para baixo, área negativa é anti-horário na tela: a face da frente
        if area == 0.0 || (self.cull == 1 && area > 0.0) || (self.cull == 2 && area < 0.0) {
            return;
        }
        if area < 0.0 {
            p.swap(1, 2);
            v.swap(1, 2);
            area = -area;
        }
        let (bx0, by0, bx1, by1) = self.bounds();
        let x0 = (p.iter().fold(f32::MAX, |m, p| m.min(p.0)).floor() as i64).max(bx0);
        let x1 = (p.iter().fold(f32::MIN, |m, p| m.max(p.0)).ceil() as i64).min(bx1);
        let y0 = (p.iter().fold(f32::MAX, |m, p| m.min(p.1)).floor() as i64).max(by0);
        let y1 = (p.iter().fold(f32::MIN, |m, p| m.max(p.1)).ceil() as i64).min(by1);
        // regra da aresta de cima/esquerda, para vizinhos não pintarem o mesmo pixel
        let edges = [(1, 2), (2, 0), (0, 1)].map(|(a, b): (usize, usize)| {
            let (dx, dy) = (p[b].0 - p[a].0, p[b].1 - p[a].1);
            (p[a].0, p[a].1, dx, dy, dy < 0.0 || (dy == 0.0 && dx > 0.0))
        });
        let pixel = self.pixel_shader();
        let size = v[0].varyings.len();
        let mut values = vec![0.0f32; size];
        let width = self.target.w as i64;
        for y in y0..y1 {
            for x in x0..x1 {
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let e = edges.map(|(ax, ay, dx, dy, keep)| {
                    let d = dx * (cy - ay) - dy * (cx - ax);
                    (d, d > 0.0 || (d == 0.0 && keep))
                });
                if !(e[0].1 && e[1].1 && e[2].1) {
                    continue;
                }
                let weight = [e[0].0 / area, e[1].0 / area, e[2].0 / area];
                let z = weight[0] * p[0].2 + weight[1] * p[1].2 + weight[2] * p[2].2;
                if z > 1.0 {
                    continue;
                }
                let i = (y * width + x) as usize;
                if self.depth_mode.0 != 0 && !depth_pass(self.depth_mode.0, z, self.depth[i]) {
                    continue;
                }
                let q = [weight[0] * p[0].3, weight[1] * p[1].3, weight[2] * p[2].3];
                let total = q[0] + q[1] + q[2];
                for (k, value) in values.iter_mut().enumerate() {
                    *value = (q[0] * v[0].varyings[k] + q[1] * v[1].varyings[k] + q[2] * v[2].varyings[k]) / total;
                }
                let color = [0, 1, 2, 3].map(|k| (values[4 + k].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                let tc = (values[0], values[1]);
                let result = if pixel {
                    let shader = self.shader.as_ref().unwrap();
                    let mut s = shader.borrow_mut();
                    s.set_varyings(&values[8..]);
                    s.run(color, texture, tc, (cx, cy))
                } else {
                    let texel = texture.map_or([255; 4], |t| sample(t, tc.0, tc.1, linear));
                    Some([0, 1, 2, 3].map(|k| (texel[k] as u32 * color[k] as u32 / 255) as u8))
                };
                let Some(c) = result else { continue };
                if self.depth_mode.1 && self.depth_mode.0 != 0 {
                    self.depth[i] = z;
                }
                self.write(x, y, c);
            }
        }
    }

    pub fn clear_depth(&mut self) {
        self.depth.clear();
        self.depth.resize((self.target.w * self.target.h) as usize, f32::MAX);
    }

    /// Preenche um polígono (coordenadas locais) pela regra par-ímpar.
    pub fn fill(&mut self, local: &[(f64, f64)]) {
        if local.len() < 3 {
            return;
        }
        let pts: Vec<(f64, f64)> = local.iter().map(|&(x, y)| self.transform.apply(x, y)).collect();
        if pts.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
            return;
        }
        if self.gpu.is_some() {
            let color = self.color;
            let out: Vec<_> = gpu::triangulate(&pts).into_iter().flatten().map(|i| (pts[i].0, pts[i].1, 0.0, 0.0, color)).collect();
            self.gpu_triangles(0, &out);
            return;
        }
        let (bx0, by0, bx1, by1) = self.bounds();
        let min = pts.iter().fold(f64::MAX, |m, p| m.min(p.1));
        let max = pts.iter().fold(f64::MIN, |m, p| m.max(p.1));
        let first = ((min - 0.5).ceil() as i64).max(by0);
        let last = ((max - 0.5).ceil() as i64).min(by1);
        let mut xs = Vec::new();
        for y in first..last {
            let cy = y as f64 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a.1 <= cy) != (b.1 <= cy) {
                    xs.push(a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks_exact(2) {
                let x0 = ((pair[0] - 0.5).ceil() as i64).max(bx0);
                let x1 = ((pair[1] - 0.5).ceil() as i64).min(bx1);
                if self.stencil_write.is_none() && self.stencil_test.is_none() && self.mask == [true; 4] && !self.pixel_shader() {
                    if x1 > x0 {
                        let row = y * self.target.w as i64;
                        for p in self.target.pixels[((row + x0) * 4) as usize..((row + x1) * 4) as usize].chunks_exact_mut(4) {
                            blend(p, self.color, self.blend);
                        }
                    }
                } else {
                    for x in x0..x1 {
                        self.put(x, y, self.color);
                    }
                }
            }
        }
    }

    pub fn stroke(&mut self, pts: &[(f64, f64)], width: f64, closed: bool) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        let segments = if closed { n } else { n - 1 };
        for i in 0..segments {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy);
            if len == 0.0 {
                continue;
            }
            let (ux, uy) = (dx / len * width / 2.0, dy / len * width / 2.0);
            self.fill(&[
                (a.0 - ux - uy, a.1 - uy + ux),
                (b.0 + ux - uy, b.1 + uy + ux),
                (b.0 + ux + uy, b.1 + uy - ux),
                (a.0 - ux + uy, a.1 - uy - ux),
            ]);
        }
    }

    /// Desenha o pedaço `quad` (x, y, w, h) da imagem na origem local, tingido pela cor atual.
    pub fn image(&mut self, img: &Image, quad: [f64; 4], local: Transform, linear: bool) {
        let t = self.transform.mul(local);
        let Some(inv) = t.inverse() else { return };
        let [qx, qy, qw, qh] = quad;
        if !(qw > 0.0 && qh > 0.0) {
            return;
        }
        let corners = [t.apply(0.0, 0.0), t.apply(qw, 0.0), t.apply(qw, qh), t.apply(0.0, qh)];
        if corners.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
            return;
        }
        if let Some(source) = self.gpu.as_ref().map(|g| g.source) {
            let color = self.color;
            let (w, h) = (img.w as f64, img.h as f64);
            let uv = [(qx, qy), (qx + qw, qy), (qx + qw, qy + qh), (qx, qy + qh)];
            let out = [0, 1, 2, 0, 2, 3].map(|i| (corners[i].0, corners[i].1, (uv[i].0 / w) as f32, (uv[i].1 / h) as f32, color));
            if let Some(g) = &mut self.gpu {
                g.linear = linear;
            }
            self.gpu_triangles(source, &out);
            return;
        }
        let (bx0, by0, bx1, by1) = self.bounds();
        let lo = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min).floor() as i64;
        let hi = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MIN, f64::max).ceil() as i64;
        let (x0, x1) = (lo(|p| p.0).max(bx0), hi(|p| p.0).min(bx1));
        let (y0, y1) = (lo(|p| p.1).max(by0), hi(|p| p.1).min(by1));
        let tint = self.color;
        let texel = |u: f64, v: f64| {
            let x = (qx + u.clamp(0.0, qw - 0.001)).clamp(0.0, img.w as f64 - 1.0);
            let y = (qy + v.clamp(0.0, qh - 0.001)).clamp(0.0, img.h as f64 - 1.0);
            img.get(x as u32, y as u32)
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let (u, v) = inv.apply(x as f64 + 0.5, y as f64 + 0.5);
                if u < 0.0 || v < 0.0 || u >= qw || v >= qh {
                    continue;
                }
                if self.pixel_shader() {
                    let tc = (((qx + u) / img.w as f64) as f32, ((qy + v) / img.h as f64) as f32);
                    self.shade(x, y, tint, Some(img), tc);
                    continue;
                }
                let mut c = if linear {
                    let (u, v) = (u - 0.5, v - 0.5);
                    let (fu, fv) = (u - u.floor(), v - v.floor());
                    let s = [texel(u, v), texel(u + 1.0, v), texel(u, v + 1.0), texel(u + 1.0, v + 1.0)];
                    let w = [(1.0 - fu) * (1.0 - fv), fu * (1.0 - fv), (1.0 - fu) * fv, fu * fv];
                    let alpha: f64 = (0..4).map(|i| s[i][3] as f64 * w[i]).sum();
                    let mut out = [0, 0, 0, alpha.round() as u8];
                    for k in 0..3 {
                        let sum: f64 = (0..4).map(|i| s[i][k] as f64 * s[i][3] as f64 * w[i]).sum();
                        out[k] = if alpha > 0.0 { (sum / alpha).round() as u8 } else { 0 };
                    }
                    out
                } else {
                    texel(u, v)
                };
                for i in 0..4 {
                    c[i] = (c[i] as u32 * tint[i] as u32 / 255) as u8;
                }
                self.put(x, y, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retangulo_preenche_so_o_interior() {
        let mut c = Canvas::new(32, 32);
        c.fill(&[(2.0, 2.0), (6.0, 2.0), (6.0, 6.0), (2.0, 6.0)]);
        assert_eq!(c.target.get(2, 2), [255; 4]);
        assert_eq!(c.target.get(5, 5), [255; 4]);
        assert_eq!(c.target.get(6, 6), [0, 0, 0, 255]);
    }

    #[test]
    fn transformacao_e_recorte() {
        let mut c = Canvas::new(32, 32);
        c.transform = Transform::translate(30.0, 30.0);
        c.fill(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        assert_eq!(c.target.get(31, 31), [255; 4]);
        assert_eq!(c.target.get(29, 29), [0, 0, 0, 255]);
    }
}
