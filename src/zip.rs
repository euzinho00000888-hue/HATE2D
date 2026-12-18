//! ZIP (formato dos .love): lê "stored" e "deflate", grava "stored".
use crate::zlib::inflate;

const MAX_TOTAL: usize = 200 * 1024 * 1024;

fn u16at(d: &[u8], i: usize) -> Option<usize> {
    d.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
}
fn u32at(d: &[u8], i: usize) -> Option<usize> {
    d.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// Posição do registro final do ZIP, se houver.
fn end_record(d: &[u8]) -> Option<usize> {
    let last = d.len().checked_sub(22)?;
    (last.saturating_sub(65_535)..=last)
        .rev()
        .find(|&i| d[i..].starts_with(b"PK\x05\x06") && u16at(d, i + 20) == Some(d.len() - i - 22))
}

/// Lista (caminho, conteúdo). Aceita dados antes do ZIP (jogo "fundido" no executável).
pub fn read(d: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = "arquivo .love/.zip corrompido";
    let end = end_record(d).ok_or("não é um arquivo .love/.zip")?;
    let count = u16at(d, end + 10).ok_or(bad)?;
    let (size, offset) = (u32at(d, end + 12).ok_or(bad)?, u32at(d, end + 16).ok_or(bad)?);
    let prefix = end.checked_sub(size + offset).ok_or(bad)?;
    let mut pos = prefix + offset;
    let (mut files, mut total) = (Vec::new(), 0usize);
    for _ in 0..count {
        if !d.get(pos..).is_some_and(|r| r.starts_with(b"PK\x01\x02")) {
            return Err(bad.into());
        }
        let method = u16at(d, pos + 10).ok_or(bad)?;
        let packed = u32at(d, pos + 20).ok_or(bad)?;
        let (n, extra, comment) = (u16at(d, pos + 28).ok_or(bad)?, u16at(d, pos + 30).ok_or(bad)?, u16at(d, pos + 32).ok_or(bad)?);
        let local = prefix + u32at(d, pos + 42).ok_or(bad)?;
        let name = String::from_utf8_lossy(d.get(pos + 46..pos + 46 + n).ok_or(bad)?).replace('\\', "/");
        pos += 46 + n + extra + comment;
        if name.ends_with('/') {
            continue;
        }
        let start = local + 30 + u16at(d, local + 26).ok_or(bad)? + u16at(d, local + 28).ok_or(bad)?;
        let body = d.get(start..start + packed).ok_or(bad)?;
        let data = match method {
            0 => body.to_vec(),
            8 => inflate(body, MAX_TOTAL - total)?,
            _ => return Err(format!("compressão não suportada em {name}")),
        };
        total += data.len();
        if total > MAX_TOTAL {
            return Err("jogo grande demais".into());
        }
        files.push((name, data));
    }
    Ok(files)
}

pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |mut c, &b| {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
        }
        c
    })
}

pub fn write(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let offset = out.len() as u32;
        let mut common = Vec::new();
        // versão, flags (UTF-8), método, hora, data
        for v in [20u16, 0x800, 0, 0, 0x21] {
            common.extend(v.to_le_bytes());
        }
        common.extend(crc32(data).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(data);
        dir.extend(b"PK\x01\x02");
        dir.extend(20u16.to_le_bytes());
        dir.extend(&common);
        dir.extend([0u8; 10]);
        dir.extend(offset.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let offset = out.len() as u32;
    out.extend(&dir);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(offset.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}
