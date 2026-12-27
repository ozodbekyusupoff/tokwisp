//! Embeds the built dashboard, the published benchmark results and the benchmark fixtures.
//! A missing folder gives an empty list, so the program builds without Node and without results.
use std::{env, fmt::Write, fs, path::Path, path::PathBuf};

fn files(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        if e.path().is_dir() {
            files(&e.path(), &format!("{name}/"), out);
        } else {
            out.push((name, e.path()));
        }
    }
}

fn list(root: &Path, dir: &str) -> Vec<(String, PathBuf)> {
    let dir = root.join(dir);
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut out = Vec::new();
    files(&dir, "", &mut out);
    out.sort();
    out
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../..")
        .canonicalize()
        .unwrap();
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    let mut code = String::new();
    for (name, dir) in [
        ("DASHBOARD", "apps/dashboard/dist"),
        ("BENCHMARKS", "benchmarks/results"),
    ] {
        writeln!(code, "pub static {name}: &[(&str, &[u8])] = &[").unwrap();
        for (file, path) in list(&root, dir) {
            writeln!(
                code,
                "    ({file:?}, include_bytes!({:?})),",
                path.to_str().unwrap()
            )
            .unwrap();
        }
        code.push_str("];\n");
    }
    fs::write(out.join("assets.rs"), code).unwrap();

    // The list names its files "fixtures/<name>".
    let manifest = root.join("benchmarks/fixtures.json");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let mut code = match manifest.is_file() {
        true => format!(
            "static FIXTURES: &str = include_str!({:?});\n",
            manifest.to_str().unwrap()
        ),
        false => "static FIXTURES: &str = \"[]\";\n".into(),
    };
    code.push_str("static TEXTS: &[(&str, &[u8])] = &[\n");
    for (file, path) in list(&root, "benchmarks/fixtures") {
        writeln!(
            code,
            "    ({:?}, include_bytes!({:?})),",
            format!("fixtures/{file}"),
            path.to_str().unwrap()
        )
        .unwrap();
    }
    code.push_str("];\n");
    fs::write(out.join("fixtures.rs"), code).unwrap();
}
