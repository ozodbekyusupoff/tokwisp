//! `tokwisp update` and scripts/install.sh against a local web server with an invented release.
#![cfg(unix)]
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-musl",
    "aarch64-unknown-linux-musl",
];

/// Serves a directory; returns its base address.
fn server(root: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut lines = BufReader::new(s.try_clone().unwrap()).lines();
            let first = lines.next().unwrap().unwrap_or_default();
            while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
            let path = root.join(
                first
                    .split(' ')
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/'),
            );
            let (status, body) =
                fs::read(path).map_or(("404 Not Found", vec![]), |b| ("200 OK", b));
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(&body);
        }
    });
    base
}

/// `<dir>/latest/download` with an archive per target. The program inside is a script that knows its version.
fn release(dir: &Path, version: &str) {
    let out = dir.join("latest/download");
    fs::create_dir_all(&out).unwrap();
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        vec![],
        flate2::Compression::fast(),
    ));
    let program = format!("#!/bin/sh\necho 'tokwisp {version}'\n");
    for (name, data, mode) in [
        ("tokwisp", program.as_str(), 0o755),
        ("tw", program.as_str(), 0o755),
        ("LICENSE", "MIT", 0o644),
        ("README.md", "x", 0o644),
    ] {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(mode);
        h.set_cksum();
        tar.append_data(&mut h, name, data.as_bytes()).unwrap();
    }
    let archive = tar.into_inner().unwrap().finish().unwrap();
    let sum: String = Sha256::digest(&archive)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut sums = String::new();
    for t in TARGETS {
        for name in [
            format!("tokwisp-{version}-{t}.tar.gz"),
            format!("tokwisp-{t}.tar.gz"),
        ] {
            fs::write(out.join(&name), &archive).unwrap();
            sums.push_str(&format!("{sum}  {name}\n"));
        }
    }
    fs::write(out.join("SHA256SUMS"), sums).unwrap();
}

fn spoil_archives(dir: &Path) {
    for e in fs::read_dir(dir.join("latest/download")).unwrap().flatten() {
        if e.path().extension().is_some_and(|x| x == "gz") {
            fs::write(e.path(), "not what was promised").unwrap();
        }
    }
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn update_replaces_the_program_and_its_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let (web, bin) = (tmp.path().join("web"), tmp.path().join("bin"));
    fs::create_dir_all(&bin).unwrap();
    let (exe, tw) = (bin.join("tokwisp"), bin.join("tw"));
    fs::copy(env!("CARGO_BIN_EXE_tokwisp"), &exe).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_tokwisp"), &tw).unwrap();
    let original = fs::read(&exe).unwrap();
    let base = server(web.clone());
    let run = |args: &[&str]| {
        Command::new(&exe)
            .arg("update")
            .args(args)
            .env("TOKWISP_BASE_URL", &base)
            .env("TOKWISP_HOME", tmp.path().join("data"))
            .output()
            .unwrap()
    };

    assert!(
        !run(&[]).status.success(),
        "no release: an error, not a crash"
    );
    release(&web, env!("CARGO_PKG_VERSION"));
    assert!(text(&run(&[])).contains("up to date"));

    release(&web, "99.0.0");
    let o = run(&["--check"]);
    assert!(
        o.status.success() && text(&o).contains("99.0.0 is available"),
        "{}",
        text(&o)
    );
    assert_eq!(fs::read(&exe).unwrap(), original);

    spoil_archives(&web);
    let o = run(&[]);
    assert!(
        !o.status.success() && text(&o).contains("checksum"),
        "{}",
        text(&o)
    );
    assert_eq!(fs::read(&exe).unwrap(), original);

    release(&web, "99.0.0");
    let o = run(&[]);
    assert!(o.status.success(), "{}", text(&o));
    for p in [&exe, &tw] {
        assert!(
            text(&Command::new(p).output().unwrap()).contains("99.0.0"),
            "{}",
            p.display()
        );
    }
    assert_eq!(
        fs::read_dir(&bin).unwrap().count(),
        2,
        "no temporary files stay"
    );
}

#[test]
fn update_refuses_plain_http() {
    let o = Command::new(env!("CARGO_BIN_EXE_tokwisp"))
        .arg("update")
        .env("TOKWISP_BASE_URL", "http://example.com")
        .output()
        .unwrap();
    assert!(!o.status.success() && text(&o).contains("https://"));
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install.sh")
}

#[test]
fn install_script() {
    let tmp = tempfile::tempdir().unwrap();
    let web = tmp.path().join("web");
    release(&web, "1.2.3");
    let base = server(web.clone());
    let home = tmp.path().join("home with space");
    fs::create_dir_all(&home).unwrap();
    let run = |dir: Option<&Path>, extra: &str| {
        let mut c = Command::new("/bin/sh");
        c.arg(script())
            .env_clear()
            .env("HOME", &home)
            .env("PATH", format!("{extra}/usr/bin:/bin"))
            .env("TOKWISP_BASE_URL", &base);
        if let Some(d) = dir {
            c.env("TOKWISP_INSTALL_DIR", d);
        }
        c.output().unwrap()
    };

    let o = run(None, "");
    assert!(o.status.success(), "{}", text(&o));
    let bin = home.join(".local/bin");
    for p in ["tokwisp", "tw"] {
        assert_eq!(
            text(&Command::new(bin.join(p)).output().unwrap()),
            "tokwisp 1.2.3\n"
        );
    }
    assert!(
        text(&o).contains("PATH") && text(&o).contains("tokwisp init"),
        "{}",
        text(&o)
    );
    assert_eq!(
        fs::read_dir(&home).unwrap().count(),
        1,
        "no profile is touched"
    );
    assert!(run(None, "").status.success(), "a second run upgrades");

    // Another program called tw is left alone.
    let other = tmp.path().join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("tw"), "#!/bin/sh\necho timewarrior\n").unwrap();
    fs::set_permissions(other.join("tw"), fs::Permissions::from_mode(0o755)).unwrap();
    let target = tmp.path().join("custom");
    let o = run(Some(&target), &format!("{}:", other.display()));
    assert!(o.status.success(), "{}", text(&o));
    assert!(target.join("tokwisp").exists() && !target.join("tw").exists());

    // Also when our own tw comes first on PATH and the other one is in the target folder.
    let mixed = tmp.path().join("mixed");
    fs::create_dir_all(&mixed).unwrap();
    fs::copy(other.join("tw"), mixed.join("tw")).unwrap();
    let o = run(Some(&mixed), &format!("{}:", bin.display()));
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        fs::read_to_string(mixed.join("tw"))
            .unwrap()
            .contains("timewarrior"),
        "{}",
        text(&o)
    );

    // A wrong checksum or a missing checksum file installs nothing.
    spoil_archives(&web);
    let empty = tmp.path().join("empty");
    let o = run(Some(&empty), "");
    assert!(
        !o.status.success() && text(&o).contains("checksum"),
        "{}",
        text(&o)
    );
    assert!(!empty.join("tokwisp").exists());
    release(&web, "1.2.3");
    fs::remove_file(web.join("latest/download/SHA256SUMS")).unwrap();
    assert!(!run(Some(&empty), "").status.success());
    assert!(!empty.join("tokwisp").exists());
}

#[test]
fn a_cut_install_script_does_nothing() {
    let text = fs::read_to_string(script()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    // Every prefix that ends at a line break, except the complete file.
    let ends: Vec<usize> = text
        .match_indices('\n')
        .map(|(i, _)| i)
        .filter(|i| *i + 1 < text.len())
        .collect();
    for end in ends {
        let part = tmp.path().join("part.sh");
        fs::write(&part, &text[..end]).unwrap();
        let o = Command::new("/bin/sh")
            .arg(&part)
            .env_clear()
            .env("HOME", tmp.path().join("none"))
            .env("PATH", "/usr/bin:/bin")
            .env("TOKWISP_BASE_URL", "http://127.0.0.1:9")
            .output()
            .unwrap();
        assert!(o.stdout.is_empty(), "{}", &text[..end]);
    }
    assert!(!tmp.path().join("none").exists());
}
