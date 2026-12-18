// Compila o Lua (lua/) e o native/shim.c numa biblioteca estática, sem crates externos.
use std::{env, fs, path::PathBuf, process::Command};

fn tool(name: &str, target: &str, default: &str) -> String {
    env::var(format!("{name}_{}", target.replace('-', "_")))
        .or_else(|_| env::var(name))
        .unwrap_or_else(|_| default.into())
}

fn main() {
    let target = env::var("TARGET").unwrap();
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let cc = tool("CC", &target, "cc");
    let ar = tool("AR", &target, "ar");

    let mut sources: Vec<PathBuf> = fs::read_dir("lua")
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "c"))
        .collect();
    sources.push("native/shim.c".into());
    sources.push("native/physics.c".into());
    sources.extend(fs::read_dir("box2d/src").unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "c")));

    let mut objects = Vec::new();
    for src in &sources {
        // o prefixo evita que arquivos de mesmo nome em pastas diferentes colidam
        let dir = src.parent().unwrap().to_string_lossy().replace(['/', '\\'], "-");
        let obj = out.join(format!("{dir}-{}.o", src.file_stem().unwrap().to_string_lossy()));
        let mut cmd = Command::new(&cc);
        // Box2D precisa de C17; sem SIMD para valer igual em todos os processadores
        cmd.args(["-c", "-O2", "-std=gnu17", "-DNDEBUG", "-DBOX2D_DISABLE_SIMD", "-Ilua", "-Ibox2d/include", "-Ibox2d/src"]);
        if !target.contains("windows") {
            cmd.arg("-fPIC");
        }
        cmd.arg(src).arg("-o").arg(&obj);
        assert!(cmd.status().expect("compilador C não encontrado").success(), "falha em {src:?}");
        objects.push(obj);
    }
    let lib = out.join("liblua54.a");
    let _ = fs::remove_file(&lib);
    assert!(Command::new(&ar).arg("crs").arg(&lib).args(&objects).status().expect("ar não encontrado").success());

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=lua54");
    if !target.contains("windows") {
        println!("cargo:rustc-link-lib=m");
    }
    println!("cargo:rerun-if-changed=lua");
    println!("cargo:rerun-if-changed=native");
    println!("cargo:rerun-if-changed=box2d");
}
