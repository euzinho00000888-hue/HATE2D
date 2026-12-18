//! Arquivos do projeto: caminhos relativos seguros, pasta de save e importação de .love.
use crate::zip;
use std::path::{Path, PathBuf};

/// Aceita "assets/img/heroi 1.png"; recusa "..", caminhos absolutos e ocultos.
pub fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 240
        && p.split('/').all(|s| {
            !s.is_empty() && !s.starts_with('.') && !s.ends_with('.') && !s.chars().any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
        })
}

/// Todos os arquivos (recursivo), com "/" e sem os ocultos.
pub fn list(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, depth: u32, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            let rel = format!("{prefix}{name}");
            let Ok(kind) = e.file_type() else { continue };
            if !valid_path(&name) || out.len() >= 5000 {
                continue;
            }
            if kind.is_dir() && depth < 12 {
                walk(&e.path(), &format!("{rel}/"), depth + 1, out);
            } else if kind.is_file() {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, "", 0, &mut out);
    out.sort();
    out
}

pub fn write(root: &Path, name: &str, data: &[u8]) -> std::io::Result<()> {
    let path = root.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, data)
}

/// Lê um .love e devolve os arquivos, tirando a pasta-raiz se o main.lua estiver dentro dela.
pub fn open_love(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut files = zip::read(data)?;
    files.retain(|(n, _)| !n.starts_with("__MACOSX/"));
    if !files.iter().any(|(n, _)| n == "main.lua") {
        let root = files
            .iter()
            .filter_map(|(n, _)| n.strip_suffix("/main.lua"))
            .min_by_key(|r| r.len())
            .map(|r| format!("{r}/"))
            .ok_or("o arquivo .hate/.love não tem main.lua")?;
        files = files.into_iter().filter_map(|(n, d)| Some((n.strip_prefix(&root)?.to_string(), d))).collect();
    }
    files.retain(|(n, _)| valid_path(n));
    Ok(files)
}

/// Substitui o projeto pelo .love; os arquivos antigos vão para uma pasta de backup.
pub fn import(project: &Path, data: &[u8]) -> Result<(), String> {
    let files = open_love(data)?;
    let io = |e: std::io::Error| e.to_string();
    let stamp = std::time::UNIX_EPOCH.elapsed().map(|d| d.as_millis()).unwrap_or(0);
    let backup: PathBuf = project.join(format!(".backup/{stamp}"));
    std::fs::create_dir_all(&backup).map_err(io)?;
    for e in std::fs::read_dir(project).map_err(io)?.flatten() {
        let name = e.file_name();
        if name != ".backup" && name != ".save" {
            std::fs::rename(e.path(), backup.join(name)).map_err(io)?;
        }
    }
    for (name, data) in files {
        write(project, &name, &data).map_err(io)?;
    }
    Ok(())
}
