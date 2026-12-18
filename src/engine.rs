//! Liga o Lua ao renderizador e roda os callbacks estilo LÖVE.
use crate::fs::{self, valid_path};
use crate::gfx::{Blend, Canvas, Image, Mesh, Transform};
use crate::jpeg;
use crate::png;
use crate::shader::Shader;
use std::rc::Rc;
use crate::ttf::Font;
use crate::zlib;
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

mod threads;

#[allow(non_camel_case_types)]
type lua_State = c_void;
type CFunction = unsafe extern "C" fn(*mut lua_State) -> c_int;

extern "C" {
    fn luaL_newstate() -> *mut lua_State;
    fn lua_close(l: *mut lua_State);
    fn lua_gettop(l: *mut lua_State) -> c_int;
    fn lua_settop(l: *mut lua_State, idx: c_int);
    fn lua_tonumberx(l: *mut lua_State, idx: c_int, isnum: *mut c_int) -> f64;
    fn lua_tolstring(l: *mut lua_State, idx: c_int, len: *mut usize) -> *const c_char;
    fn lua_pushnumber(l: *mut lua_State, n: f64);
    fn lua_pushlstring(l: *mut lua_State, s: *const c_char, len: usize) -> *const c_char;
    fn lua_pushnil(l: *mut lua_State);
    fn lua_pushboolean(l: *mut lua_State, b: c_int);
    fn lua_pushcclosure(l: *mut lua_State, f: CFunction, n: c_int);
    fn lua_setglobal(l: *mut lua_State, name: *const c_char);
    fn lua_getglobal(l: *mut lua_State, name: *const c_char) -> c_int;
    fn luaL_loadbufferx(l: *mut lua_State, b: *const c_char, n: usize, name: *const c_char, mode: *const c_char) -> c_int;
    fn lua_pcallk(l: *mut lua_State, nargs: c_int, nres: c_int, msgh: c_int, ctx: isize, k: *const c_void) -> c_int;
    fn hate_openlibs(l: *mut lua_State);
    fn hate_physics(l: *mut lua_State);
    fn hate_arm(l: *mut lua_State);
    fn hate_cancel_flag(flag: *const bool);
}

/// Estado visível para as funções chamadas pelo Lua (uma thread de jogo).
pub struct Host {
    pub canvas: Canvas,
    pub title: String,
    pub log: String,
    pub project: PathBuf,
    pub save: PathBuf,
    pub quit: bool,
    /// O jogo pediu para recomeçar.
    pub restart: bool,
    /// Imagens e canvas do jogo, indexados por id (a partir de 1).
    pub images: Vec<Option<Image>>,
    /// Enquanto um canvas está ativo: (id dele, a tela guardada).
    pub active: Option<(usize, Image)>,
    /// Comandos de som para a IDE tocar.
    pub audio: String,
    /// Fontes carregadas; a 0 é a embutida.
    pub fonts: Vec<Font>,
    pub meshes: Vec<Option<Mesh>>,
    /// O próximo jogo desenha na GPU da janela.
    pub want_gpu: bool,
    /// Profundidade da tela guardada enquanto um canvas está ativo.
    screen_depth: Vec<f32>,
    pub shaders: Vec<Rc<RefCell<Shader>>>,
    /// Canais e threads do jogo atual.
    pub session: Arc<threads::Session>,
    /// Este estado é o de uma thread do jogo?
    pub worker: bool,
}

impl Host {
    fn add_image(&mut self, img: Image) -> Option<usize> {
        let used: usize = self.images.iter().flatten().map(|i| i.pixels.len()).sum();
        if used + img.pixels.len() > 400 * 1024 * 1024 {
            return None;
        }
        let id = match self.images.iter().position(Option::is_none) {
            Some(i) if self.active.as_ref().map_or(true, |a| a.0 != i + 1) => {
                self.images[i] = Some(img);
                i
            }
            _ => {
                self.images.push(Some(img));
                self.images.len() - 1
            }
        };
        Some(id + 1)
    }

    pub fn set_canvas(&mut self, id: usize) {
        if let Some((old, screen)) = self.active.take() {
            let canvas = std::mem::replace(&mut self.canvas.target, screen);
            self.images[old - 1] = Some(canvas);
            self.canvas.depth = std::mem::take(&mut self.screen_depth);
        }
        if let Some(img) = id.checked_sub(1).and_then(|i| self.images.get_mut(i)).and_then(Option::take) {
            self.active = Some((id, std::mem::replace(&mut self.canvas.target, img)));
            // cada canvas começa com a profundidade limpa
            self.screen_depth = std::mem::take(&mut self.canvas.depth);
        }
        let target = self.active.as_ref().map_or(0, |a| a.0 as u32);
        if let Some(g) = &mut self.canvas.gpu {
            g.target(target);
        }
    }
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host {
        canvas: Canvas::new(800, 600), title: String::new(), log: String::new(),
        project: PathBuf::new(), save: PathBuf::new(), quit: false, restart: false,
        images: Vec::new(), active: None, audio: String::new(), fonts: Vec::new(), shaders: Vec::new(), meshes: Vec::new(), want_gpu: false, screen_depth: Vec::new(),
        session: threads::Session::new(), worker: false,
    });
}

pub fn with_host<R>(f: impl FnOnce(&mut Host) -> R) -> R {
    HOST.with(|h| f(&mut h.borrow_mut()))
}

unsafe fn num(l: *mut lua_State, i: c_int) -> f64 {
    lua_tonumberx(l, i, std::ptr::null_mut())
}

unsafe fn bytes(l: *mut lua_State, i: c_int) -> Vec<u8> {
    let mut len = 0;
    let p = lua_tolstring(l, i, &mut len);
    if p.is_null() {
        Vec::new()
    } else {
        std::slice::from_raw_parts(p as *const u8, len).to_vec()
    }
}

unsafe fn text(l: *mut lua_State, i: c_int) -> String {
    String::from_utf8_lossy(&bytes(l, i)).into_owned()
}

unsafe fn push_bytes(l: *mut lua_State, b: &[u8]) {
    lua_pushlstring(l, b.as_ptr() as *const c_char, b.len());
}

/// Pontos a partir do argumento `first`: x1, y1, x2, y2...
unsafe fn points(l: *mut lua_State, first: c_int) -> Vec<(f64, f64)> {
    let top = lua_gettop(l);
    (first..top).step_by(2).map(|i| (num(l, i), num(l, i + 1))).collect()
}

fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

unsafe fn color_arg(l: *mut lua_State) -> [u8; 4] {
    [byte(num(l, 1)), byte(num(l, 2)), byte(num(l, 3)), byte(num(l, 4))]
}

unsafe extern "C" fn h_color(l: *mut lua_State) -> c_int {
    let c = color_arg(l);
    with_host(|h| h.canvas.color = c);
    0
}
unsafe extern "C" fn h_background(l: *mut lua_State) -> c_int {
    let c = color_arg(l);
    with_host(|h| h.canvas.background = c);
    0
}
unsafe extern "C" fn h_clear(l: *mut lua_State) -> c_int {
    let c = color_arg(l);
    with_host(|h| {
        h.canvas.clear(c);
        h.canvas.depth.clear();
    });
    0
}
unsafe extern "C" fn h_fill(l: *mut lua_State) -> c_int {
    let p = points(l, 1);
    with_host(|h| h.canvas.fill(&p));
    0
}
// (largura, fechado, x1, y1, ...)
unsafe extern "C" fn h_stroke(l: *mut lua_State) -> c_int {
    let (w, closed) = (num(l, 1), num(l, 2) != 0.0);
    let p = points(l, 3);
    with_host(|h| h.canvas.stroke(&p, w, closed));
    0
}
// (fonte, tamanho, texto) desenhado a partir da origem local
unsafe extern "C" fn h_text(l: *mut lua_State) -> c_int {
    let (id, size, s) = (num(l, 1) as usize, font_size(num(l, 2)), text(l, 3));
    with_host(|h| {
        let Some(font) = h.fonts.get_mut(id) else { return };
        let (ascent, mut x, smooth) = (font.ascent(size), 0.0, !font.is_bitmap());
        for c in s.chars().take(4000) {
            let g = font.glyph(c, size);
            if g.image.w == 0 {
                x += g.advance;
                continue;
            }
            let at = Transform::translate(x + g.left, ascent + g.top);
            if let Some(gpu) = h.canvas.gpu.as_mut() {
                let next = crate::gpu::GLYPHS + gpu.glyphs.len() as u32;
                let tex = *gpu.glyphs.entry((id, size, c)).or_insert(next);
                if !gpu.uploaded.contains(&tex) {
                    gpu.texture(tex, g.image.w.max(1), g.image.h.max(1), &g.image.pixels);
                }
                gpu.source = tex;
            }
            h.canvas.image(&g.image, [0.0, 0.0, g.image.w as f64, g.image.h as f64], at, smooth);
            x += g.advance;
        }
    });
    0
}
/// Garante que a textura existe na GPU e a usa no próximo desenho.
fn gpu_texture(h: &mut Host, id: usize) {
    let Some(g) = h.canvas.gpu.as_mut() else { return };
    let key = id as u32;
    g.source = key;
    if id == 0 || g.uploaded.contains(&key) || g.canvases.contains(&key) || g.videos.contains(&key) {
        return;
    }
    match id.checked_sub(1).and_then(|i| h.images.get(i)).and_then(Option::as_ref) {
        Some(img) => g.texture(key, img.w, img.h, &img.pixels),
        None => g.source = 0,
    }
}
/// A imagem mudou: precisa subir de novo.
fn gpu_dirty(h: &mut Host, id: usize) {
    if let Some(g) = h.canvas.gpu.as_mut() {
        g.uploaded.remove(&(id as u32));
    }
}
fn font_size(v: f64) -> u32 {
    (v as u32).clamp(4, 200)
}
// (arquivo) -> id da fonte | nil, erro
unsafe extern "C" fn h_newfont(l: *mut lua_State) -> c_int {
    let font = find(&text(l, 1))
        .and_then(|p| std::fs::read(p).ok())
        .ok_or_else(|| "arquivo não encontrado".to_string())
        .and_then(Font::new);
    match font {
        Ok(f) => {
            let id = with_host(|h| {
                (h.fonts.len() < 64).then(|| {
                    h.fonts.push(f);
                    h.fonts.len() - 1
                })
            });
            match id {
                Some(id) => lua_pushnumber(l, id as f64),
                None => lua_pushnil(l),
            }
            1
        }
        Err(e) => {
            lua_pushnil(l);
            push_bytes(l, e.as_bytes());
            2
        }
    }
}
// (imagem, caracteres, espaço extra) -> id da fonte | nil, erro
unsafe extern "C" fn h_imagefont(l: *mut lua_State) -> c_int {
    let (id, glyphs, spacing) = (num(l, 1) as usize, text(l, 2), num(l, 3).clamp(-64.0, 64.0));
    let font = with_host(|h| {
        let img = id.checked_sub(1).and_then(|i| h.images.get(i)).and_then(Option::as_ref).ok_or("imagem inválida")?;
        let font = Font::image(img, &glyphs, spacing)?;
        if h.fonts.len() >= 64 {
            return Err("fontes demais".to_string());
        }
        h.fonts.push(font);
        Ok(h.fonts.len() - 1)
    });
    match font {
        Ok(id) => {
            lua_pushnumber(l, id as f64);
            1
        }
        Err(e) => {
            lua_pushnil(l);
            push_bytes(l, e.as_bytes());
            2
        }
    }
}
// (fonte, tamanho, texto) -> largura, altura da linha, ascendente
unsafe extern "C" fn h_measure(l: *mut lua_State) -> c_int {
    let (id, size, s) = (num(l, 1) as usize, font_size(num(l, 2)), text(l, 3));
    let m = with_host(|h| h.fonts.get(id).map_or((0.0, 0.0, 0.0), |f| (f.width(&s, size), f.height(size), f.ascent(size))));
    lua_pushnumber(l, m.0);
    lua_pushnumber(l, m.1);
    lua_pushnumber(l, m.2);
    3
}
unsafe extern "C" fn h_push(_: *mut lua_State) -> c_int {
    with_host(|h| {
        if h.canvas.stack.len() < 256 {
            h.canvas.stack.push(h.canvas.transform)
        }
    });
    0
}
unsafe extern "C" fn h_pop(_: *mut lua_State) -> c_int {
    with_host(|h| {
        if let Some(t) = h.canvas.stack.pop() {
            h.canvas.transform = t
        }
    });
    0
}
unsafe extern "C" fn h_origin(_: *mut lua_State) -> c_int {
    with_host(|h| h.canvas.transform = Transform::ID);
    0
}
// (tipo, a, b): 1 = translate, 2 = scale, 3 = rotate, 4 = shear
unsafe extern "C" fn h_transform(l: *mut lua_State) -> c_int {
    let (kind, a, b) = (num(l, 1) as i32, num(l, 2), num(l, 3));
    let t = match kind {
        1 => Transform::translate(a, b),
        2 => Transform::scale(a, b),
        4 => Transform::shear(a, b),
        _ => Transform::rotate(a),
    };
    with_host(|h| h.canvas.transform = h.canvas.transform.mul(t));
    0
}
unsafe extern "C" fn h_size(l: *mut lua_State) -> c_int {
    let (w, ht) = with_host(|h| (h.canvas.target.w, h.canvas.target.h));
    lua_pushnumber(l, w as f64);
    lua_pushnumber(l, ht as f64);
    2
}
unsafe extern "C" fn h_setmode(l: *mut lua_State) -> c_int {
    let (w, ht) = (num(l, 1) as u32, num(l, 2) as u32);
    with_host(|h| {
        h.set_canvas(0);
        let mut old = std::mem::replace(&mut h.canvas, Canvas::new(w, ht));
        h.canvas.gpu = old.gpu.take();
        h.canvas.color = old.color;
        h.canvas.background = old.background;
        h.canvas.clear(old.background);
    });
    0
}
unsafe extern "C" fn h_title(l: *mut lua_State) -> c_int {
    let s = text(l, 1);
    with_host(|h| h.title = s);
    0
}
unsafe extern "C" fn h_log(l: *mut lua_State) -> c_int {
    let s = text(l, 1);
    with_host(|h| {
        if h.log.len() < 4000 {
            h.log.push_str(&s);
            h.log.push('\n');
        }
    });
    0
}
unsafe extern "C" fn h_quit(l: *mut lua_State) -> c_int {
    let restart = num(l, 1) == 1.0;
    with_host(|h| {
        h.quit = true;
        h.restart = restart;
    });
    0
}
/// Como no LÖVE: a pasta de save tem prioridade sobre os arquivos do jogo.
fn find(name: &str) -> Option<PathBuf> {
    if !valid_path(name) {
        return None;
    }
    with_host(|h| [h.save.join(name), h.project.join(name)]).into_iter().find(|p| p.exists())
}
unsafe extern "C" fn h_read(l: *mut lua_State) -> c_int {
    match find(&text(l, 1)).and_then(|p| std::fs::read(p).ok()) {
        Some(data) => push_bytes(l, &data),
        None => lua_pushnil(l),
    }
    1
}
unsafe extern "C" fn h_write(l: *mut lua_State) -> c_int {
    let (name, data) = (text(l, 1), bytes(l, 2));
    let ok = data.len() <= 8_000_000 && valid_path(&name) && fs::write(&with_host(|h| h.save.clone()), &name, &data).is_ok();
    lua_pushboolean(l, ok as c_int);
    1
}
unsafe extern "C" fn h_remove(l: *mut lua_State) -> c_int {
    let name = text(l, 1);
    let ok = valid_path(&name) && std::fs::remove_file(with_host(|h| h.save.join(&name))).is_ok();
    lua_pushboolean(l, ok as c_int);
    1
}
unsafe extern "C" fn h_mkdir(l: *mut lua_State) -> c_int {
    let name = text(l, 1);
    let ok = valid_path(&name) && std::fs::create_dir_all(with_host(|h| h.save.join(&name))).is_ok();
    lua_pushboolean(l, ok as c_int);
    1
}
// devolve "file", "directory" ou nil
unsafe extern "C" fn h_info(l: *mut lua_State) -> c_int {
    match find(&text(l, 1)) {
        Some(p) => push_bytes(l, if p.is_dir() { b"directory" } else { b"file" }),
        None => lua_pushnil(l),
    }
    1
}
// nomes dentro de uma pasta, separados por "\n"
unsafe extern "C" fn h_list(l: *mut lua_State) -> c_int {
    let dir = text(l, 1);
    let dir = dir.trim_matches('/');
    let mut names = std::collections::BTreeSet::new();
    if dir.is_empty() || valid_path(dir) {
        for root in with_host(|h| [h.save.clone(), h.project.clone()]) {
            for e in std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten() {
                if let Ok(n) = e.file_name().into_string() {
                    if valid_path(&n) {
                        names.insert(n);
                    }
                }
            }
        }
    }
    push_bytes(l, names.into_iter().collect::<Vec<_>>().join("\n").as_bytes());
    1
}
// (arquivo) -> id, largura, altura | nil, erro
unsafe extern "C" fn h_newimage(l: *mut lua_State) -> c_int {
    let name = text(l, 1);
    let result = find(&name)
        .and_then(|p| std::fs::read(p).ok())
        .ok_or_else(|| "arquivo não encontrado".to_string())
        .and_then(|d| if d.starts_with(&[0xff, 0xd8]) { jpeg::decode(&d) } else { png::decode(&d) })
        .and_then(|img| {
            let (w, h) = (img.w, img.h);
            with_host(|host| host.add_image(img)).map(|id| (id, w, h)).ok_or("memória de imagens esgotada".into())
        });
    match result {
        Ok((id, w, h)) => {
            lua_pushnumber(l, id as f64);
            lua_pushnumber(l, w as f64);
            lua_pushnumber(l, h as f64);
            3
        }
        Err(e) => {
            lua_pushnil(l);
            push_bytes(l, e.as_bytes());
            2
        }
    }
}
// (largura, altura) -> id de um canvas transparente
unsafe extern "C" fn h_newcanvas(l: *mut lua_State) -> c_int {
    let side = |v: f64| (v as u32).clamp(1, crate::gfx::MAX_SIDE);
    let img = Image::new(side(num(l, 1)), side(num(l, 2)));
    let (w, ht) = (img.w, img.h);
    let id = with_host(|h| {
        let id = h.add_image(img)?;
        if let Some(g) = h.canvas.gpu.as_mut() {
            g.canvas(id as u32, w, ht);
        }
        Some(id)
    });
    match id {
        Some(id) => lua_pushnumber(l, id as f64),
        None => lua_pushnil(l),
    }
    1
}
unsafe extern "C" fn h_free(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    with_host(|h| {
        if h.active.as_ref().map_or(true, |a| a.0 != id) {
            if let Some(slot) = id.checked_sub(1).and_then(|i| h.images.get_mut(i)) {
                *slot = None;
            }
            if let Some(g) = h.canvas.gpu.as_mut() {
                g.free(id as u32);
            }
        }
    });
    0
}
unsafe extern "C" fn h_setcanvas(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    with_host(|h| h.set_canvas(id));
    0
}
// (id, qx, qy, qw, qh, x, y, r, sx, sy, ox, oy, kx, ky, linear)
unsafe extern "C" fn h_draw(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    let a: Vec<f64> = (2..=15).map(|i| num(l, i)).collect();
    let local = Transform::translate(a[4], a[5])
        .mul(Transform::rotate(a[6]))
        .mul(Transform::scale(a[7], a[8]))
        .mul(Transform::shear(a[11], a[12]))
        .mul(Transform::translate(-a[9], -a[10]));
    with_host(|h| {
        // vídeos (ids a partir de 2 milhões) só aparecem no modo GPU
        if id > 2_000_000 {
            let t = h.canvas.transform.mul(local).0.map(|v| v as f32);
            let color = h.canvas.color;
            if let Some(g) = h.canvas.gpu.as_mut() {
                g.video(id as u32, t, color);
            }
            return;
        }
        gpu_texture(h, id);
        if let Some(Some(img)) = id.checked_sub(1).map(|i| h.images.get(i).and_then(Option::as_ref)) {
            h.canvas.image(img, [a[0], a[1], a[2], a[3]], local, a[13] != 0.0);
        }
    });
    0
}
unsafe extern "C" fn h_blend(l: *mut lua_State) -> c_int {
    let mode = match num(l, 1) as i32 {
        1 => Blend::Add,
        2 => Blend::Multiply,
        3 => Blend::Replace,
        _ => Blend::Alpha,
    };
    with_host(|h| h.canvas.blend = mode);
    0
}
unsafe extern "C" fn h_scissor(l: *mut lua_State) -> c_int {
    let rect = (lua_gettop(l) >= 4).then(|| [num(l, 1) as i64, num(l, 2) as i64, num(l, 3) as i64, num(l, 4) as i64]);
    with_host(|h| h.canvas.scissor = rect);
    0
}
unsafe extern "C" fn h_audio(l: *mut lua_State) -> c_int {
    let s = text(l, 1);
    with_host(|h| {
        if h.audio.len() < 8000 {
            h.audio.push_str(&s);
            h.audio.push('\n');
        }
    });
    0
}
unsafe extern "C" fn h_os(l: *mut lua_State) -> c_int {
    let os: &[u8] = if cfg!(target_os = "android") {
        b"Android"
    } else if cfg!(target_os = "windows") {
        b"Windows"
    } else if cfg!(target_os = "macos") {
        b"OS X"
    } else {
        b"Linux"
    };
    push_bytes(l, os);
    1
}

fn image_mut(h: &mut Host, id: usize) -> Option<&mut Image> {
    if h.active.as_ref().is_some_and(|a| a.0 == id) {
        Some(&mut h.canvas.target)
    } else {
        h.images.get_mut(id.checked_sub(1)?)?.as_mut()
    }
}
unsafe fn push_new(l: *mut lua_State, img: Option<Image>) -> c_int {
    match img.and_then(|img| {
        let (w, h) = (img.w, img.h);
        with_host(|host| host.add_image(img)).map(|id| (id, w, h))
    }) {
        Some((id, w, h)) => {
            lua_pushnumber(l, id as f64);
            lua_pushnumber(l, w as f64);
            lua_pushnumber(l, h as f64);
            3
        }
        None => {
            lua_pushnil(l);
            1
        }
    }
}
// (id) -> cópia; id 0 copia a tela
unsafe extern "C" fn h_clone(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    let img = with_host(|h| {
        if id == 0 {
            Some(h.canvas.target.clone())
        } else {
            image_mut(h, id).map(|i| i.clone())
        }
    });
    push_new(l, img)
}
unsafe extern "C" fn h_getpixel(l: *mut lua_State) -> c_int {
    let (id, x, y) = (num(l, 1) as usize, num(l, 2), num(l, 3));
    let px = with_host(|h| {
        image_mut(h, id)
            .filter(|i| x >= 0.0 && y >= 0.0 && x < i.w as f64 && y < i.h as f64)
            .map(|i| i.get(x as u32, y as u32))
    });
    let Some(px) = px else { return 0 };
    for v in px {
        lua_pushnumber(l, v as f64 / 255.0);
    }
    4
}
unsafe extern "C" fn h_setpixel(l: *mut lua_State) -> c_int {
    let (id, x, y) = (num(l, 1) as usize, num(l, 2), num(l, 3));
    let c = [byte(num(l, 4)), byte(num(l, 5)), byte(num(l, 6)), byte(num(l, 7))];
    let ok = with_host(|h| {
        gpu_dirty(h, id);
        match image_mut(h, id) {
        Some(i) if x >= 0.0 && y >= 0.0 && x < i.w as f64 && y < i.h as f64 => {
            i.set(x as usize, y as usize, c);
            true
        }
        _ => false,
        }
    });
    lua_pushboolean(l, ok as c_int);
    1
}
// (destino, origem): copia os pixels (Image:replacePixels)
unsafe extern "C" fn h_replace(l: *mut lua_State) -> c_int {
    let (to, from) = (num(l, 1) as usize, num(l, 2) as usize);
    with_host(|h| {
        gpu_dirty(h, to);
        if let Some(src) = image_mut(h, from).map(|i| i.clone()) {
            if let Some(dst) = image_mut(h, to) {
                *dst = src;
            }
        }
    });
    0
}
unsafe extern "C" fn h_encode(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    match with_host(|h| image_mut(h, id).map(|i| png::encode(i))) {
        Some(data) => push_bytes(l, &data),
        None => lua_pushnil(l),
    }
    1
}
// (textura ou 0, três vértices de 8 números)
unsafe extern "C" fn h_triangle(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    let mut v = [[0.0; 8]; 3];
    for (i, value) in v.iter_mut().flatten().enumerate() {
        *value = num(l, 2 + i as c_int);
    }
    with_host(|h| {
        gpu_texture(h, id);
        let texture = id.checked_sub(1).and_then(|i| h.images.get(i)).and_then(Option::as_ref);
        h.canvas.triangle(v, texture);
    });
    0
}
// (modo, valor): 0 = limpar, 1 = começar a gravar, 2 = parar, 3 = teste (comparação, valor)
unsafe extern "C" fn h_stencil(l: *mut lua_State) -> c_int {
    let (op, a, b) = (num(l, 1) as i32, num(l, 2) as u8, num(l, 3) as u8);
    with_host(|h| match op {
        0 => h.canvas.clear_stencil(),
        1 => {
            if h.canvas.stencil.len() != (h.canvas.target.w * h.canvas.target.h) as usize {
                h.canvas.clear_stencil();
            }
            h.canvas.stencil_write = Some(a);
        }
        2 => h.canvas.stencil_write = None,
        _ => h.canvas.stencil_test = (a != 0).then_some((a, b)),
    });
    0
}
unsafe extern "C" fn h_mask(l: *mut lua_State) -> c_int {
    let mask = [num(l, 1) != 0.0, num(l, 2) != 0.0, num(l, 3) != 0.0, num(l, 4) != 0.0];
    with_host(|h| h.canvas.mask = mask);
    0
}
// (código [, outro código]) -> id | nil, erro
unsafe extern "C" fn h_newshader(l: *mut lua_State) -> c_int {
    let mut sources = vec![text(l, 1)];
    if lua_gettop(l) > 1 {
        sources.push(text(l, 2));
    }
    let gpu = with_host(|h| h.canvas.gpu.is_some());
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let result = Shader::compile(&sources, gpu).and_then(|s| {
        with_host(|h| {
            if h.shaders.len() >= 128 {
                return Err("shaders demais (crie uma vez, no love.load)".into());
            }
            let id = h.shaders.len() as u32 + 1;
            if let (Some(g), Some(n)) = (h.canvas.gpu.as_mut(), &s.native) {
                g.shader(id, &n.vertex, &n.pixel);
            }
            h.shaders.push(Rc::new(RefCell::new(s)));
            Ok(h.shaders.len())
        })
    });
    match result {
        Ok(id) => {
            lua_pushnumber(l, id as f64);
            1
        }
        Err(e) => {
            lua_pushnil(l);
            push_bytes(l, e.as_bytes());
            2
        }
    }
}
fn shader(id: f64) -> Option<Rc<RefCell<Shader>>> {
    with_host(|h| h.shaders.get((id as usize).checked_sub(1)?).cloned())
}
unsafe extern "C" fn h_setshader(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as u32;
    let s = shader(id as f64);
    with_host(|h| {
        if let Some(g) = h.canvas.gpu.as_mut() {
            g.use_shader(id);
        }
        if let Some(s) = &s {
            s.borrow_mut().set_screen(h.canvas.target.w, h.canvas.target.h);
        }
        h.canvas.shader = s;
    });
    0
}
// (shader, nome, id de imagem ou 0, números...) -> nil | erro
unsafe extern "C" fn h_send(l: *mut lua_State) -> c_int {
    let (name, image) = (text(l, 2), num(l, 3) as usize);
    let data: Vec<f32> = (4..=lua_gettop(l).min(1027)).map(|i| num(l, i) as f32).collect();
    let Some(s) = shader(num(l, 1)) else { return 0 };
    let id = num(l, 1) as u32;
    let native = s.borrow().native.as_ref().map(|n| n.uniforms.get(&name).copied());
    let result = if let Some(found) = native {
        match found {
            None => Err(format!("o shader não tem o uniform '{name}'")),
            Some((0, _)) if image > 0 => with_host(|h| {
                gpu_texture(h, image);
                if let Some(g) = h.canvas.gpu.as_mut() {
                    g.sampler(id, &name, image as u32);
                }
                Ok(())
            }),
            Some((0, _)) => Err(format!("'{name}' espera uma imagem")),
            Some(_) if image > 0 => Err(format!("'{name}' não é uma imagem")),
            Some((kind, n)) => {
                let size = if kind == 3 { n as usize * n as usize } else { n as usize };
                if data.len() < size || data.len() % size != 0 {
                    Err(format!("'{name}' recebeu {} números, mas cada valor tem {size}", data.len()))
                } else {
                    with_host(|h| {
                        if let Some(g) = h.canvas.gpu.as_mut() {
                            g.uniform(id, &name, kind, n, &data);
                        }
                    });
                    Ok(())
                }
            }
        }
    } else if image > 0 {
        match with_host(|h| image_mut(h, image).map(|i| i.clone())) {
            Some(img) => s.borrow_mut().send_image(&name, img),
            None => Err("imagem inválida".into()),
        }
    } else {
        s.borrow_mut().send(&name, &data)
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            push_bytes(l, e.as_bytes());
            1
        }
    }
}
unsafe extern "C" fn h_hasuniform(l: *mut lua_State) -> c_int {
    let name = text(l, 2);
    let has = shader(num(l, 1)).is_some_and(|s| s.borrow().has_uniform(&name));
    lua_pushboolean(l, has as c_int);
    1
}
// (x, y, inverso) -> ponto transformado
unsafe extern "C" fn h_point(l: *mut lua_State) -> c_int {
    let (x, y, inverse) = (num(l, 1), num(l, 2), num(l, 3) != 0.0);
    let t = with_host(|h| h.canvas.transform);
    let (x, y) = if inverse { t.inverse().map_or((x, y), |t| t.apply(x, y)) } else { t.apply(x, y) };
    lua_pushnumber(l, x);
    lua_pushnumber(l, y);
    2
}
// (formato, dados) -> dados descomprimidos | nil, erro
unsafe extern "C" fn h_inflate(l: *mut lua_State) -> c_int {
    let (format, data) = (text(l, 1), bytes(l, 2));
    const LIMIT: usize = 32 * 1024 * 1024;
    let result = match format.as_str() {
        "zlib" => zlib::zlib(&data, LIMIT),
        "deflate" => zlib::inflate(&data, LIMIT),
        "gzip" => zlib::gzip(&data, LIMIT),
        _ => Err("formato não suportado".into()),
    };
    match result {
        Ok(out) => {
            push_bytes(l, &out);
            1
        }
        Err(e) => {
            lua_pushnil(l);
            push_bytes(l, e.as_bytes());
            2
        }
    }
}

// (id ou 0, "nome:n;...", vértices em float32) -> id
unsafe extern "C" fn h_mesh(l: *mut lua_State) -> c_int {
    let (old, layout, raw) = (num(l, 1) as usize, text(l, 2), bytes(l, 3));
    let attributes: Vec<(String, usize)> = layout
        .split(';')
        .filter_map(|a| a.split_once(':'))
        .map(|(name, n)| (name.to_string(), n.parse().unwrap_or(1).clamp(1, 4)))
        .collect();
    let stride = attributes.iter().map(|a| a.1).sum();
    let data: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let id = with_host(|h| {
        let used: usize = h.meshes.iter().flatten().map(|m| m.data.len()).sum();
        if stride == 0 || used + data.len() > 20_000_000 {
            return 0;
        }
        let mesh = Some(Mesh { attributes, stride, data });
        let at = match old.checked_sub(1).filter(|&i| i < h.meshes.len()) {
            Some(i) => i,
            None => h.meshes.iter().position(Option::is_none).unwrap_or(h.meshes.len()),
        };
        if let Some(g) = h.canvas.gpu.as_mut() {
            g.meshes.remove(&(at as u32 + 1));
        }
        if at == h.meshes.len() {
            h.meshes.push(mesh);
        } else {
            h.meshes[at] = mesh;
        }
        at + 1
    });
    lua_pushnumber(l, id as f64);
    1
}
unsafe extern "C" fn h_freemesh(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    with_host(|h| {
        if let Some(m) = id.checked_sub(1).and_then(|i| h.meshes.get_mut(i)) {
            *m = None;
        }
        if let Some(g) = h.canvas.gpu.as_mut() {
            g.free_mesh(id as u32);
        }
    });
    0
}
// (mesh, textura, linear, índices em uint32, x, y, r, sx, sy, ox, oy) -> usou shader de vértice?
unsafe extern "C" fn h_drawmesh(l: *mut lua_State) -> c_int {
    let (id, texture, linear) = (num(l, 1) as usize, num(l, 2) as usize, num(l, 3) != 0.0);
    let indices: Vec<u32> = bytes(l, 4).chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let a: Vec<f64> = (5..=11).map(|i| num(l, i)).collect();
    let local = Transform::translate(a[0], a[1])
        .mul(Transform::rotate(a[2]))
        .mul(Transform::scale(a[3], a[4]))
        .mul(Transform::translate(-a[5], -a[6]));
    with_host(|h| {
        gpu_texture(h, texture);
        let Some(Some(mesh)) = id.checked_sub(1).and_then(|i| h.meshes.get(i)) else { return };
        let image = texture.checked_sub(1).and_then(|i| h.images.get(i)).and_then(Option::as_ref);
        let to_canvas = h.active.is_some();
        if h.canvas.gpu.is_some() {
            let layout: Vec<String> = mesh.attributes.iter().map(|(name, n)| format!("{name}:{n}")).collect();
            h.canvas.gpu_mesh(id as u32, &layout.join(";"), mesh, &indices, linear, local);
        } else {
            h.canvas.mesh(mesh, &indices, image, linear, local, to_canvas);
        }
    });
    0
}
// (comparação, grava)
unsafe extern "C" fn h_depth(l: *mut lua_State) -> c_int {
    let mode = (num(l, 1) as u8, num(l, 2) != 0.0);
    with_host(|h| h.canvas.depth_mode = mode);
    0
}
unsafe extern "C" fn h_cull(l: *mut lua_State) -> c_int {
    let mode = num(l, 1) as u8;
    with_host(|h| h.canvas.cull = mode);
    0
}
// (shader) -> tem estágio de vértice?
unsafe extern "C" fn h_hasvertex(l: *mut lua_State) -> c_int {
    let has = shader(num(l, 1)).is_some_and(|s| s.borrow().has_vertex());
    lua_pushboolean(l, has as c_int);
    1
}

// (formato, dados) -> comprimido | nil
unsafe extern "C" fn h_deflate(l: *mut lua_State) -> c_int {
    let (format, data) = (text(l, 1), bytes(l, 2));
    match zlib::compress(&format, &data) {
        Some(out) => push_bytes(l, &out),
        None => lua_pushnil(l),
    }
    1
}
// -> processadores, memória em MB (0 se não der para saber)
unsafe extern "C" fn h_sysinfo(l: *mut lua_State) -> c_int {
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    let memory = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok()))
        .unwrap_or(0);
    lua_pushnumber(l, cpus as f64);
    lua_pushnumber(l, (memory / 1024) as f64);
    2
}
// () -> pasta do jogo, pasta de save; (nome) -> 1 se está no save, 2 se no jogo
unsafe extern "C" fn h_paths(l: *mut lua_State) -> c_int {
    let (project, save) = with_host(|h| (h.project.clone(), h.save.clone()));
    if lua_gettop(l) == 0 {
        push_bytes(l, project.to_string_lossy().as_bytes());
        push_bytes(l, save.to_string_lossy().as_bytes());
        return 2;
    }
    let name = text(l, 1);
    match [save, project].iter().position(|root| valid_path(&name) && root.join(&name).exists()) {
        Some(i) => lua_pushnumber(l, (i + 1) as f64),
        None => lua_pushnil(l),
    }
    1
}

const FUNCTIONS: &[(&str, CFunction)] = &[
    ("color", h_color), ("background", h_background), ("clear", h_clear), ("fill", h_fill),
    ("stroke", h_stroke), ("text", h_text), ("push", h_push), ("pop", h_pop),
    ("origin", h_origin), ("transform", h_transform), ("size", h_size), ("setmode", h_setmode),
    ("title", h_title), ("log", h_log), ("quit", h_quit), ("read", h_read), ("write", h_write),
    ("remove", h_remove), ("mkdir", h_mkdir), ("info", h_info), ("list", h_list),
    ("newimage", h_newimage), ("newcanvas", h_newcanvas), ("free", h_free), ("setcanvas", h_setcanvas),
    ("draw", h_draw), ("blend", h_blend), ("scissor", h_scissor), ("audio", h_audio), ("os", h_os), ("newfont", h_newfont), ("imagefont", h_imagefont), ("measure", h_measure), ("clone", h_clone),
    ("getpixel", h_getpixel), ("setpixel", h_setpixel), ("replace", h_replace), ("encode", h_encode),
    ("triangle", h_triangle), ("stencil", h_stencil), ("point", h_point), ("inflate", h_inflate), ("mask", h_mask), ("newshader", h_newshader), ("setshader", h_setshader), ("send", h_send), ("hasuniform", h_hasuniform),
    ("deflate", h_deflate), ("mesh", h_mesh), ("freemesh", h_freemesh), ("drawmesh", h_drawmesh), ("depth", h_depth),
    ("cull", h_cull), ("hasvertex", h_hasvertex), ("sysinfo", h_sysinfo), ("paths", h_paths),
];

const PRELUDE: &str = include_str!("prelude.lua");
const EXTRA: &str = include_str!("extra.lua");
const PHYSICS: &str = include_str!("physics.lua");
const THREAD: &str = include_str!("thread.lua");
const SYS: &str = include_str!("sys.lua");
const AUDIO: &str = include_str!("audio.lua");

pub enum Arg<'a> {
    N(f64),
    S(&'a str),
    B(bool),
}

pub struct Game {
    l: *mut lua_State,
    last: Instant,
}

impl Game {
    /// Carrega conf.lua (opcional) e main.lua da pasta e chama hate.load.
    /// `save` é onde o jogo grava seus arquivos.
    pub fn start(project: &Path, save: &Path) -> Result<Game, String> {
        with_host(|h| {
            h.canvas = Canvas::new(800, 600);
            h.canvas.gpu = h.want_gpu.then(Box::default);
            h.title = "HATE2D".into();
            h.log.clear();
            h.project = project.to_path_buf();
            h.save = save.to_path_buf();
            h.quit = false;
            h.restart = false;
            h.images.clear();
            h.active = None;
            h.audio.clear();
            h.fonts.clear();
            h.shaders.clear();
            h.meshes.clear();
            h.session.stop();
            h.session = threads::Session::new();
            h.fonts.push(Font::new(include_bytes!("../fonts/DejaVuSans.ttf").to_vec()).expect("fonte embutida"));
        });
        let mut game = Game::open()?;
        game.call("__boot", &[])?;
        Ok(game)
    }

    /// Escolhe se os próximos jogos desenham na GPU da janela (WebGL2).
    pub fn use_gpu(on: bool) {
        with_host(|h| h.want_gpu = on);
    }

    /// Um lua_State com toda a API, sem rodar o jogo.
    fn open() -> Result<Game, String> {
        let l = unsafe { luaL_newstate() };
        if l.is_null() {
            return Err("sem memória para o Lua".into());
        }
        let mut game = Game { l, last: Instant::now() };
        unsafe {
            hate_openlibs(l);
            for (name, f) in FUNCTIONS.iter().chain(threads::FUNCTIONS) {
                let n = CString::new(format!("__h_{name}")).unwrap();
                lua_pushcclosure(l, *f, 0);
                lua_setglobal(l, n.as_ptr());
            }
        }
        unsafe { hate_physics(l) };
        game.load_chunk("@prelude.lua", PRELUDE.as_bytes())?;
        game.load_chunk("@thread.lua", THREAD.as_bytes())?;
        game.load_chunk("@extra.lua", EXTRA.as_bytes())?;
        game.load_chunk("@sys.lua", SYS.as_bytes())?;
        game.load_chunk("@audio.lua", AUDIO.as_bytes())?;
        game.load_chunk("@physics.lua", PHYSICS.as_bytes())?;
        Ok(game)
    }

    fn load_chunk(&mut self, name: &str, src: &[u8]) -> Result<(), String> {
        let name = CString::new(name).unwrap();
        unsafe {
            if luaL_loadbufferx(self.l, src.as_ptr() as *const c_char, src.len(), name.as_ptr(), c"t".as_ptr()) != 0 {
                return Err(self.take_error());
            }
        }
        self.pcall(0)
    }

    fn pcall(&mut self, nargs: c_int) -> Result<(), String> {
        unsafe {
            hate_arm(self.l);
            if lua_pcallk(self.l, nargs, 0, 0, 0, std::ptr::null()) != 0 {
                return Err(self.take_error());
            }
        }
        Ok(())
    }

    fn take_error(&mut self) -> String {
        unsafe {
            let mut e = text(self.l, -1);
            if e.is_empty() {
                e = "erro desconhecido".into();
            }
            lua_settop(self.l, 0);
            e
        }
    }

    pub fn call(&mut self, function: &str, args: &[Arg]) -> Result<(), String> {
        let name = CString::new(function).unwrap();
        unsafe {
            lua_getglobal(self.l, name.as_ptr());
            for a in args {
                match a {
                    Arg::N(n) => lua_pushnumber(self.l, *n),
                    Arg::S(s) => push_bytes(self.l, s.as_bytes()),
                    Arg::B(b) => lua_pushboolean(self.l, *b as c_int),
                }
            }
        }
        self.pcall(args.len() as c_int)
    }

    /// Um evento vindo da IDE, campos separados por TAB.
    pub fn event(&mut self, line: &str) -> Result<(), String> {
        let f: Vec<&str> = line.split('\t').collect();
        let n = |i: usize| Arg::N(f.get(i).and_then(|v| v.parse().ok()).unwrap_or(0.0));
        match f[0] {
            "kd" | "ku" if f.len() > 1 => self.call("__key", &[Arg::B(f[0] == "kd"), Arg::S(f[1])]),
            "md" | "mu" | "mm" => self.call("__mouse", &[Arg::S(f[0]), n(1), n(2), n(3)]),
            "td" | "tu" | "tm" => self.call("__touch", &[Arg::S(f[0]), n(1), n(2), n(3)]),
            "ti" if f.len() > 1 => self.call("__textinput", &[Arg::S(f[1])]),
            "gd" | "gu" if f.len() > 2 => self.call("__pad", &[Arg::S(f[0]), n(1), Arg::S(f[2])]),
            "ga" if f.len() > 3 => self.call("__pad", &[Arg::S(f[0]), n(1), Arg::S(f[2]), n(3)]),
            "glerr" if f.len() > 1 => Err(f[1..].join(" ").replace('\u{1}', "\n")),
            "wh" => self.call("__wheel", &[n(1), n(2)]),
            "ae" => self.call("__audioend", &[n(1)]),
            "mr" => self.call("__sys", &[Arg::S("mr"), n(1), n(2)]),
            "se" if f.len() > 4 => self.call("__sys", &[Arg::S("se"), Arg::S(f[1]), n(2), n(3), n(4)]),
            "fo" | "vi" => self.call("__sys", &[Arg::S(f[0]), n(1)]),
            "sc" => self.call("__sys", &[Arg::S("sc"), n(1), n(2), n(3)]),
            "cb" if f.len() > 1 => self.call("__sys", &[Arg::S("cb"), Arg::S(f[1])]),
            _ => Ok(()),
        }
    }

    pub fn frame(&mut self) -> Result<(), String> {
        let now = Instant::now();
        with_host(|h| h.shaders.iter().for_each(|s| s.borrow_mut().spent = 0));
        let dt = now.duration_since(self.last).as_secs_f64().min(0.1);
        self.last = now;
        let session = with_host(|h| h.session.clone());
        let printed = session.take_log();
        with_host(|h| h.log.push_str(&printed));
        for (id, message) in session.take_errors() {
            self.call("__threaderror", &[Arg::N(id as f64), Arg::S(&message)])?;
        }
        let result = self.call("__frame", &[Arg::N(dt)]);
        with_host(|h| h.set_canvas(0));
        result
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        with_host(|h| {
            if !h.worker {
                h.session.stop();
            }
        });
        unsafe { lua_close(self.l) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, main: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hate2d-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.lua"), main).unwrap();
        dir
    }

    fn start(dir: &Path) -> Result<Game, String> {
        Game::start(dir, &dir.join(".save"))
    }

    fn run(name: &str, main: &str) {
        start(&project(name, main)).map(|_| ()).unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn roda_callbacks_e_desenha() {
        let dir = project("ok", "function love.load() x = 0 end
            function love.update(dt) x = x + 1 end
            function hate.draw() hate.graphics.setColor(1,0,0); hate.graphics.rectangle('fill',0,0,10,10); print(x) end");
        let mut g = start(&dir).unwrap();
        g.frame().unwrap();
        with_host(|h| {
            assert_eq!(&h.canvas.target.pixels[..4], &[255, 0, 0, 255]);
            assert_eq!(h.log, "1\n");
        });
    }

    #[test]
    fn erro_e_loop_infinito_sao_capturados() {
        let dir = project("err", "function love.update() while true do end end");
        let mut g = start(&dir).unwrap();
        assert!(g.frame().unwrap_err().contains("demorou"));
        let dir = project("syn", "isso nao e lua");
        assert!(start(&dir).err().unwrap().contains("main.lua"));
    }

    #[test]
    fn sandbox_sem_os_e_io() {
        run("box", "assert(io == nil and dofile == nil and os.execute == nil and os.remove == nil and os.exit == nil and os.getenv('HOME') == nil and os.time() > 0)
            assert(not hate.filesystem.write('../x', 'a'))
            assert(hate.filesystem.read('../main.lua') == nil and hate.filesystem.read('/etc/passwd') == nil)");
    }

    #[test]
    fn hatelua_operadores_compostos_e_continue() {
        run("lua", r#"
            local a = 10; a += 5; a -= 3; a *= 2; a /= 4; assert(a == 6)
            a //= 4; assert(a == 1); a %= 1; assert(a == 0)
            g = 1; g += 2; assert(g == 3)
            local up = 1; (function() up += 4 end)(); assert(up == 5)
            local s = "a"; s ..= "b" .. "c"; assert(s == "abc")
            local calls = 0
            local t = {n = {1, 2}, [true] = 1}
            local function get() calls += 1; return t end
            get().n[1] += 10; get().n[calls] += 1; get()[true] += 1; get().n.x = 0; get().n.x -= 1
            assert(t.n[1] == 11 and t.n[2] == 3 and t[true] == 2 and t.n.x == -1 and calls == 5)
            local k = "n"; t[k][1] += t[k][2]; assert(t.n[1] == 14)
            assert(1 != 2 and not (2 != 2))
            local sum = 0
            for i = 1, 6 do if i % 2 == 0 then continue end sum += i end
            local i = 0
            while i < 5 do i += 1; local x = i; if x > 2 then continue end sum += 100 end
            local j = 0
            repeat j += 1; if j == 1 then continue end until j >= 3
            for _, v in ipairs{1, 2} do for w = 1, 2 do if w == 1 then continue end sum += 1000 end end
            assert(sum == 9 + 200 + 2000, sum)
            local fs = {}
            for n = 1, 3 do local m = n; fs[n] = function() return m end; if n then continue end end
            assert(fs[1]() == 1 and fs[3]() == 3)
            local continue = 1; continue = continue + 1; assert(continue == 2)
        "#);
    }

    #[test]
    fn compatibilidade_com_luajit() {
        run("jit", r#"
            assert(tostring(10 / 2) == "5" and 3.5 .. "" == "3.5")
            assert(string.format("%d", 2.7) == "2")
            assert(unpack({1, 2}) == 1 and loadstring("return 7")() == 7)
            assert(math.pow(2, 3) == 8 and math.atan2(0, 1) == 0 and table.getn({1}) == 1)
            assert(bit.band(6, 3) == 2 and bit.bor(1, 4) == 5 and bit.lshift(1, 4) == 16 and bit.bnot(0) == -1)
            assert(love.system.getOS() ~= nil and require("love.math") == love.math)
        "#);
    }

    #[test]
    fn png_imagem_canvas_e_arquivos() {
        // PNG 2x2 RGBA: vermelho, verde / azul, transparente (zlib sem compressão)
        let png: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 29, 73, 68, 65, 84, 120, 1, 1, 18, 0, 237, 255, 0, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 255, 255,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 73, 69, 78, 68, 0, 0, 0, 0,
        ];
        let dir = project("png", r#"
            function love.load()
              img = love.graphics.newImage("assets/a.png")
              assert(img:getWidth() == 2 and img:getHeight() == 2)
              cv = love.graphics.newCanvas(4, 4)
              love.graphics.setCanvas(cv); love.graphics.draw(img, 0, 0, 0, 2); love.graphics.setCanvas()
              assert(love.filesystem.write("s/placar.txt", "42"))
              assert(love.filesystem.read("s/placar.txt") == "42")
              assert(love.filesystem.getInfo("assets").type == "directory")
              assert(love.filesystem.getDirectoryItems("assets")[1] == "a.png")
            end
            function love.draw()
              love.graphics.draw(cv, 10, 10)
              love.graphics.draw(img, love.graphics.newQuad(1, 0, 1, 1, 2, 2), 0, 0)
            end
        "#);
        crate::fs::write(&dir, "assets/a.png", png).unwrap();
        let mut g = start(&dir).unwrap_or_else(|e| panic!("{e}"));
        g.frame().unwrap();
        with_host(|h| {
            let t = &h.canvas.target;
            assert_eq!(t.get(0, 0), [0, 255, 0, 255]);
            assert_eq!(t.get(11, 11), [255, 0, 0, 255]);
            assert_eq!(t.get(12, 10), [0, 255, 0, 255]);
            assert_eq!(t.get(10, 12), [0, 0, 255, 255]);
            assert_eq!(t.get(13, 13), [0, 0, 0, 255]);
        });
    }

    #[test]
    fn fisica_box2d() {
        let dir = project("phys", r#"
            function love.load()
              love.physics.setMeter(64)
              world = love.physics.newWorld(0, 9.81 * 64, true)
              ground = love.physics.newBody(world, 400, 500)
              floor = love.physics.newFixture(ground, love.physics.newRectangleShape(800, 40))
              ball = love.physics.newBody(world, 400, 100, "dynamic")
              fix = love.physics.newFixture(ball, love.physics.newCircleShape(20), 1)
              fix:setRestitution(0.4); fix:setUserData("bola")
              sensor = love.physics.newFixture(ground, love.physics.newRectangleShape(0, -200, 100, 10))
              sensor:setSensor(true)
              hits, passed = 0, 0
              world:setCallbacks(function(a, b)
                if a == sensor or b == sensor then passed += 1 else hits += 1 end
              end)
              local x, y
              world:rayCast(400, 0, 400, 600, function(f, px, py) if f == fix then x, y = px, py end return 0 end)
              assert(math.abs(y - 80) < 1, y)
              assert(fix:testPoint(400, 100) and not fix:testPoint(0, 0))
              local a = love.physics.newBody(world, 100, 100, "dynamic")
              love.physics.newFixture(a, love.physics.newPolygonShape(-10, -10, 10, -10, 0, 10))
              local j = love.physics.newRevoluteJoint(ground, a, 100, 100)
              local mj = love.physics.newMouseJoint(ball, 400, 100); mj:setTarget(400, 100); mj:destroy()
              pinned = a
            end
            function love.update(dt) world:update(1 / 60) end
            function love.draw()
              love.graphics.polygon("fill", ground:getWorldPoints(floor:getShape():getPoints()))
              love.graphics.circle("fill", ball:getX(), ball:getY(), 20)
            end
        "#);
        let mut g = start(&dir).unwrap_or_else(|e| panic!("{e}"));
        for _ in 0..240 {
            g.frame().unwrap_or_else(|e| panic!("{e}"));
        }
        g.load_chunk("@check", b"assert(math.abs(ball:getY() - 460) < 3, ball:getY()); assert(hits >= 1 and passed >= 1)
            assert(math.abs(pinned:getX() - 100) < 25 and pinned:getY() < 130, pinned:getY())
            fix:destroy(); ball:destroy(); world:destroy(); assert(ball:isDestroyed())").unwrap();
        // usar um corpo destruído vira erro do Lua, não um travamento
        assert!(g.load_chunk("@check", b"ball:getX()").is_err());
    }

    #[test]
    fn imagedata_mesh_stencil_texto_e_modulos() {
        run("extra", r#"
            local g = love.graphics
            local d = love.image.newImageData(4, 4)
            d:mapPixel(function() return 1, 0, 0, 1 end)
            d:setPixel(1, 1, 0, 1, 0)
            local r, gg = d:getPixel(1, 1); assert(r == 0 and gg == 1)
            d:encode("png", "x.png")
            local again = love.image.newImageData("x.png")
            assert(again:getPixel(0, 0) == 1 and select(2, again:getPixel(1, 1)) == 1)
            local c = g.newCanvas(40, 40)
            g.setCanvas(c)
            g.stencil(function() g.rectangle("fill", 0, 0, 10, 10) end, "replace", 1)
            g.setStencilTest("greater", 0)
            g.rectangle("fill", 0, 0, 40, 40)
            g.setStencilTest()
            local mesh = g.newMesh({{20, 20, 0, 0, 0, 1, 0, 1}, {40, 20, 1, 0, 0, 1, 0, 1}, {20, 40, 0, 1, 0, 1, 0, 1}}, "triangles")
            g.draw(mesh)
            g.setCanvas()
            local out = c:newImageData()
            assert(out:getPixel(5, 5) == 1 and select(4, out:getPixel(15, 5)) == 0)
            assert(select(2, out:getPixel(23, 23)) == 1)
            local font = g.newFont(20)
            assert(font:getWidth("MMM") > font:getWidth("iii") and font:getHeight() >= 20)
            local _, lines = font:getWrap("um dois três quatro", 60); assert(#lines > 1)
            g.print({{1, 0, 0}, "ação ", {0, 1, 0}, "é\nnova"}, 0, 0)
            g.draw(g.newText(font, "olá"), 1, 1)
            local t = love.math.newTransform(10, 20, math.pi / 2, 2)
            local x, y = t:transformPoint(1, 0); assert(math.abs(x - 10) < 1e-6 and math.abs(y - 22) < 1e-6)
            assert(math.abs(t:inverseTransformPoint(x, y) - 1) < 1e-6)
            g.push(); g.applyTransform(t); local px, py = g.transformPoint(1, 0); g.pop()
            assert(math.abs(px - 10) < 1e-6 and math.abs(py - 22) < 1e-6, px .. " " .. py)
            assert(#love.math.triangulate(0, 0, 10, 0, 10, 10, 5, 5, 0, 10) == 3)
            assert(love.data.encode("string", "base64", "hate2d") == "aGF0ZTJk")
            assert(love.data.decode("string", "base64", "aGF0ZQ==") == "hate")
        "#);
    }

    #[test]
    fn exemplos_rodam() {
        for (name, source) in crate::EXAMPLES {
            let mut g = start(&project(name, source)).unwrap_or_else(|e| panic!("{name}: {e}"));
            for e in ["kd\tspace", "md\t10\t10\t1", "td\t1\t10\t10", "ti\ta", "gd\t1\ta", "ga\t1\tleftx\t0.5", "wh\t0\t1"] {
                g.event(e).unwrap_or_else(|e| panic!("{name}: {e}"));
            }
            for _ in 0..30 {
                g.frame().unwrap_or_else(|e| panic!("{name}: {e}"));
            }
        }
    }

    #[test]
    fn shaders_threads_hate() {
        let dir = project(
            "novos",
            r#"
            local out = hate.thread.newChannel()
            local t = hate.thread.newThread("local c = ...\nc:push({a = 41 + 1})\n")
            t:start(out)
            local got = out:demand(5)
            assert(got and got.a == 42, "thread")
            local cv = hate.graphics.newCanvas(4, 4)
            local sh = hate.graphics.newShader("vec4 effect(vec4 c, Image t, vec2 a, vec2 b) { return vec4(0.0, 1.0, 0.0, 1.0); }")
            hate.graphics.setCanvas(cv)
            hate.graphics.setShader(sh)
            hate.graphics.rectangle("fill", 0, 0, 4, 4)
            hate.graphics.setShader()
            hate.graphics.setCanvas()
            local r, g = cv:newImageData():getPixel(1, 1)
            assert(r == 0 and g == 1, "shader")
            hate.thread.newThread("while true do end\n"):start()
            "#,
        );
        let game = start(&dir);
        assert!(game.is_ok(), "{:?}", game.err());
        // fechar o jogo encerra a thread em laço sem travar
        drop(game);
    }
}
