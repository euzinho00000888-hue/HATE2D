//! HATE2D: servidor local da IDE. O jogo roda aqui em Rust; o navegador/WebView só mostra os frames.
mod engine;
mod fs;
mod gpu;
mod gfx;
mod jpeg;
mod png;
mod server;
mod shader;
mod ttf;
mod zip;
mod zlib;

pub const EXAMPLES: &[(&str, &str)] = &[
    ("bolinha", include_str!("../examples/bolinha.lua")),
    ("nave", include_str!("../examples/nave.lua")),
    ("recursos", include_str!("../examples/recursos.lua")),
    ("fisica", include_str!("../examples/fisica.lua")),
];

use std::path::{Path, PathBuf};

const HELP: &str = "uso:
  hate2d [PASTA]              abre a IDE no projeto da pasta
  hate2d jogo.hate            roda um jogo (.hate ou .love)
  hate2d --pack PASTA x.hate  empacota a pasta num jogo
opções: --port N  --no-open  --watch-stdin";

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_else(|| ".".into()).into()
}

/// Extrai um .hate/.love numa pasta temporária nova; o save fica em ~/.hate2d/save/<nome>.
fn unpack(data: &[u8], name: &str) -> Result<(PathBuf, PathBuf), String> {
    let files = fs::open_love(data)?;
    let stamp = std::time::UNIX_EPOCH.elapsed().map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("hate2d-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    for (file, data) in files {
        fs::write(&dir, &file, &data).map_err(|e| e.to_string())?;
    }
    Ok((dir, home().join(".hate2d/save").join(name)))
}

fn stem(p: &Path) -> String {
    p.file_stem().and_then(|s| s.to_str()).filter(|s| fs::valid_path(s)).unwrap_or("jogo").to_string()
}

fn pack(dir: &str, out: &str) -> Result<(), String> {
    let dir = Path::new(dir);
    let files: Vec<(String, Vec<u8>)> = fs::list(dir)
        .into_iter()
        .filter_map(|n| std::fs::read(dir.join(&n)).ok().map(|d| (n, d)))
        .collect();
    if !files.iter().any(|f| f.0 == "main.lua") {
        return Err("a pasta não tem main.lua".into());
    }
    std::fs::write(out, zip::write(&files)).map_err(|e| e.to_string())
}

fn start() -> Result<(), String> {
    let mut path: Option<PathBuf> = None;
    let (mut port, mut open, mut watch) = (0u16, true, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--port" => port = args.next().and_then(|p| p.parse().ok()).unwrap_or(0),
            "--no-open" => open = false,
            "--watch-stdin" => watch = true,
            "--pack" => return pack(&args.next().ok_or(HELP)?, &args.next().ok_or(HELP)?),
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => path = Some(a.into()),
        }
    }
    // jogo "fundido": cat hate2d.exe jogo.hate > meujogo.exe
    let fused = if path.is_none() {
        std::env::current_exe().ok().and_then(|exe| {
            let data = std::fs::read(&exe).ok()?;
            fs::open_love(&data).ok()?;
            Some((data, stem(&exe)))
        })
    } else {
        None
    };
    let game = match (&path, fused) {
        (_, Some(f)) => Some(f),
        (Some(p), None) if p.is_file() => Some((std::fs::read(p).map_err(|e| e.to_string())?, stem(p))),
        _ => None,
    };
    let play = game.is_some();
    let (dir, save) = match game {
        Some((data, name)) => unpack(&data, &name)?,
        None => {
            let dir = path.unwrap_or_else(|| home().join("hate2d_projeto"));
            let save = dir.join(".save");
            (dir, save)
        }
    };
    server::run(server::Options { dir, save, play, port, open, watch }).map_err(|e| e.to_string())
}

fn main() {
    if let Err(e) = start() {
        eprintln!("HATE2D: {e}");
        std::process::exit(1);
    }
}
