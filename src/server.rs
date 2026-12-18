//! HTTP mínimo, só em 127.0.0.1 e protegido por um token aleatório.
use crate::engine::{with_host, Game};
use crate::fs::{self, valid_path};
use crate::zip;
use crate::EXAMPLES;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

const PAGE: &str = include_str!("../ui/index.html");
const GL: &str = include_str!("../ui/gl.js");
const AUDIO: &str = include_str!("../ui/audio.js");
const MAX_BODY: usize = 64 * 1024 * 1024;

struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    host: String,
    body: Vec<u8>,
    stream: TcpStream,
}

impl Request {
    fn param(&self, key: &str) -> &str {
        self.query.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v)
    }
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn parse(stream: TcpStream) -> Option<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?).take((MAX_BODY + 16_384) as u64);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?;
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    let query = q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect();
    let path = path.to_string();
    let (mut host, mut length) = (String::new(), 0usize);
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).ok()? == 0 || h.trim().is_empty() {
            break;
        }
        let (k, v) = h.split_once(':')?;
        match k.to_ascii_lowercase().as_str() {
            "host" => host = v.trim().to_string(),
            "content-length" => length = v.trim().parse().ok()?,
            _ => {}
        }
    }
    if length > MAX_BODY {
        return None;
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request { method, path, query, host, body, stream })
}

fn reply(mut stream: &TcpStream, status: &str, kind: &str, extra: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{extra}\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body));
}

fn text(r: &Request, status: &str, body: &str) {
    reply(&r.stream, status, "text/plain; charset=utf-8", "", body.as_bytes());
}

fn token() -> String {
    (0..2).map(|i| {
        let mut h = RandomState::new().build_hasher();
        h.write_u32(i);
        format!("{:016x}", h.finish())
    })
    .collect()
}

struct State {
    dir: PathBuf,
    save: PathBuf,
    game: Option<Game>,
    error: String,
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "mp3" => "audio/mpeg",
        _ => "text/plain; charset=utf-8",
    }
}

impl State {
    fn export(&self) -> Vec<u8> {
        let files: Vec<(String, Vec<u8>)> = fs::list(&self.dir)
            .into_iter()
            .filter_map(|n| std::fs::read(self.dir.join(&n)).ok().map(|d| (n, d)))
            .collect();
        zip::write(&files)
    }

    fn frame(&mut self, events: &str) {
        let Some(game) = self.game.as_mut() else { return };
        let result = events.lines().try_for_each(|l| game.event(l)).and_then(|_| game.frame());
        if let Err(e) = result {
            self.error = e;
            self.game = None;
        } else if with_host(|h| h.quit) {
            self.game = None;
            if with_host(|h| h.restart) {
                match Game::start(&self.dir, &self.save) {
                    Ok(g) => self.game = Some(g),
                    Err(e) => self.error = e,
                }
            }
        }
    }

    fn send_frame(&mut self, r: &Request) {
        let (pixels, w, h, title, log, gpu) = with_host(|h| {
            let (w, ht) = (h.canvas.target.w, h.canvas.target.h);
            let (body, gpu) = match h.canvas.gpu.as_mut() {
                Some(g) => (g.take(w, ht), true),
                None => (h.canvas.target.pixels.clone(), false),
            };
            (body, w, ht, h.title.clone(), std::mem::take(&mut h.log), gpu)
        });
        let audio = with_host(|h| std::mem::take(&mut h.audio));
        let extra = format!(
            "X-Gl: {}\r\nX-W: {w}\r\nX-H: {h}\r\nX-Running: {}\r\nX-Title: {}\r\nX-Log: {}\r\nX-Error: {}\r\nX-Audio: {}\r\n",
            gpu as u8,
            self.game.is_some() as u8,
            encode(&title),
            encode(&log),
            encode(&std::mem::take(&mut self.error)),
            encode(&audio),
        );
        reply(&r.stream, "200 OK", "application/octet-stream", &extra, &pixels);
    }

    fn handle(&mut self, r: Request) {
        let name = r.param("name").to_string();
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "/api/files") => text(&r, "200 OK", &fs::list(&self.dir).join("\n")),
            // o save do jogo tem prioridade (ex.: um som gravado por ele)
            ("GET", "/api/file") if valid_path(&name) => {
                match std::fs::read(self.save.join(&name)).ok().filter(|_| r.param("game") == "1").map_or_else(|| std::fs::read(self.dir.join(&name)), Ok) {
                    Ok(data) => reply(&r.stream, "200 OK", content_type(&name), "X-Content-Type-Options: nosniff\r\n", &data),
                    Err(_) => text(&r, "404 Not Found", "arquivo não existe"),
                }
            }
            ("POST", "/api/file") if valid_path(&name) => match fs::write(&self.dir, &name, &r.body) {
                Ok(()) => text(&r, "200 OK", "salvo"),
                Err(e) => text(&r, "500 Internal Server Error", &e.to_string()),
            },
            ("POST", "/api/delete") if valid_path(&name) && name != "main.lua" => {
                let _ = std::fs::remove_file(self.dir.join(&name));
                text(&r, "200 OK", "apagado");
            }
            ("POST", "/api/import") => {
                self.game = None;
                match fs::import(&self.dir, &r.body) {
                    Ok(()) => text(&r, "200 OK", "importado"),
                    Err(e) => text(&r, "400 Bad Request", &e),
                }
            }
            ("GET", "/api/export") => reply(
                &r.stream,
                "200 OK",
                "application/zip",
                if r.param("fmt") == "love" {
                    "Content-Disposition: attachment; filename=\"jogo.love\"\r\n"
                } else {
                    "Content-Disposition: attachment; filename=\"jogo.hate\"\r\n"
                },
                &self.export(),
            ),
            ("GET", "/api/examples") => {
                let names: Vec<&str> = EXAMPLES.iter().map(|e| e.0).collect();
                text(&r, "200 OK", &names.join("\n"));
            }
            ("GET", "/api/example") => match EXAMPLES.iter().find(|e| e.0 == name) {
                Some(e) => text(&r, "200 OK", e.1),
                None => text(&r, "404 Not Found", "sem exemplo"),
            },
            ("POST", "/api/run") => {
                self.game = None;
                self.error.clear();
                Game::use_gpu(r.param("gl") == "1");
                match Game::start(&self.dir, &self.save) {
                    Ok(g) => self.game = Some(g),
                    Err(e) => self.error = e,
                }
                self.send_frame(&r);
            }
            ("POST", "/api/stop") => {
                self.game = None;
                text(&r, "200 OK", "parado");
            }
            ("POST", "/api/frame") => {
                self.frame(&String::from_utf8_lossy(&r.body));
                self.send_frame(&r);
            }
            _ => text(&r, "400 Bad Request", "pedido inválido"),
        }
    }
}

pub struct Options {
    pub dir: PathBuf,
    pub save: PathBuf,
    /// Só jogar (um .hate, .love ou executável fundido), sem editor.
    pub play: bool,
    pub port: u16,
    pub open: bool,
    pub watch: bool,
}

pub fn run(o: Options) -> std::io::Result<()> {
    let Options { dir, save, play, port, open, watch } = o;
    std::fs::create_dir_all(&dir)?;
    if !dir.join("main.lua").exists() {
        std::fs::write(dir.join("main.lua"), EXAMPLES[0].1)?;
    }
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let port = listener.local_addr()?.port();
    let secret = token();
    let url = format!("http://127.0.0.1:{port}/?k={secret}{}", if play { "&play=1" } else { "" });
    println!("HATE2D_URL={url}");
    println!("Projeto: {}", dir.display());
    std::io::stdout().flush()?;
    if open {
        open_browser(&url);
    }
    if watch {
        // encerra junto com o app Android que iniciou o processo
        std::thread::spawn(|| {
            let mut buf = [0u8; 64];
            while matches!(std::io::stdin().read(&mut buf), Ok(n) if n > 0) {}
            std::process::exit(0);
        });
    }

    // Cada conexão é lida numa thread; o Lua roda só nesta.
    let (tx, rx) = mpsc::channel::<Request>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                if let Some(r) = parse(stream) {
                    let _ = tx.send(r);
                }
            });
        }
    });

    let mut state = State { dir, save, game: None, error: String::new() };
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    for r in rx {
        if !hosts.contains(&r.host) {
            text(&r, "403 Forbidden", "host não permitido");
        } else if r.method == "GET" && r.path == "/" {
            reply(&r.stream, "200 OK", "text/html; charset=utf-8", "", PAGE.replace("/*GL*/", GL).replace("/*AUDIO*/", AUDIO).as_bytes());
        } else if r.param("k") != secret {
            text(&r, "403 Forbidden", "token inválido");
        } else {
            state.handle(r);
        }
    }
    Ok(())
}

fn open_browser(url: &str) {
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", &url.replace('&', "^&")]);
        c
    } else {
        let mut c = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        c.arg(url);
        c
    };
    if cmd.spawn().is_err() {
        println!("Abra no navegador: {url}");
    }
}
