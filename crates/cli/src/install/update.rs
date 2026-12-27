//! `tokwisp update`: the only network access of this module, and only on this explicit command.
use super::{files, short};
use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const RELEASES: &str = "https://github.com/ozodbekyusupoff/tokwisp/releases";
const MAX_BYTES: u64 = 200 << 20;

const TARGET: Option<&str> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("aarch64-apple-darwin")
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some("x86_64-apple-darwin")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("x86_64-unknown-linux-musl")
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some("aarch64-unknown-linux-musl")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("x86_64-pc-windows-gnu")
} else {
    None
};

pub fn update(args: &[String]) -> i32 {
    let args = match super::parse(args, "update [--check]", &["--check"], 0) {
        Ok(a) => a,
        Err(code) => return code,
    };
    super::report(run(args.has("--check")))
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    // A redirect may not lead from https to plain http either.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .https_only(url.starts_with("https://"))
        .user_agent(concat!("tokwisp/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let reply = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    reply
        .into_body()
        .into_with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

fn run(check: bool) -> Result<i32, String> {
    let target =
        TARGET.ok_or("there is no ready-made build for this system; build it with cargo")?;
    let base = std::env::var("TOKWISP_BASE_URL")
        .ok()
        .filter(|b| !b.is_empty())
        .unwrap_or(RELEASES.into());
    let base = base.trim_end_matches('/');
    let local = ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .any(|l| base.starts_with(l));
    if !base.starts_with("https://") && !local {
        return Err("TOKWISP_BASE_URL must start with https://".into());
    }
    let sums = String::from_utf8(get(&format!("{base}/latest/download/SHA256SUMS"))?)
        .map_err(|_| "SHA256SUMS is not text")?;
    let (version, asset, sum) =
        newest(&sums, target).ok_or(format!("the latest release has no build for {target}"))?;
    let current = env!("CARGO_PKG_VERSION");
    if !newer(&version, current) {
        println!("TokWisp {current} is up to date.");
        return Ok(0);
    }
    println!("TokWisp {version} is available (this is {current}).");
    if check {
        println!("Install it with: tokwisp update");
        return Ok(0);
    }
    let exe = super::agents::binary()?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if let Some(how) = managed(&exe) {
        return Err(format!(
            "this copy was installed by a package manager; update it with: {how}"
        ));
    }
    let archive = get(&format!("{base}/latest/download/{asset}"))?;
    if files::sha(&archive) != sum {
        return Err(format!(
            "{asset} does not match its checksum; nothing was changed"
        ));
    }
    let new = unpack(&archive)?;
    install(&exe, &new, &version)?;
    println!("Updated {} to {version}.", short(&exe));
    println!("Run `tokwisp init` to refresh the entries in your agents.");
    Ok(0)
}

/// (version, file name, checksum) of our build in a SHA256SUMS file.
fn newest(sums: &str, target: &str) -> Option<(String, String, String)> {
    let ext = if target.contains("windows") {
        "zip"
    } else {
        "tar.gz"
    };
    let tail = format!("-{target}.{ext}");
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim().trim_start_matches('*');
        let version = name.strip_prefix("tokwisp-")?.strip_suffix(&tail)?;
        let hex = sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit());
        (hex && numbers(version).is_some())
            .then(|| (version.into(), name.into(), sum.to_lowercase()))
    })
}

fn numbers(v: &str) -> Option<[u64; 3]> {
    let mut n = v.split('.').map(|x| x.parse().ok());
    let out = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(out)
}

fn newer(a: &str, b: &str) -> bool {
    numbers(a) > numbers(b)
}

fn managed(exe: &Path) -> Option<&'static str> {
    let has = |name: &str| exe.components().any(|c| c.as_os_str() == name);
    if has("node_modules") {
        Some("npx -y github:ozodbekyusupoff/tokwisp --version")
    } else if has("Cellar") {
        Some("brew upgrade tokwisp")
    } else {
        None
    }
}

const PROGRAM: &str = if cfg!(windows) {
    "tokwisp.exe"
} else {
    "tokwisp"
};

#[cfg(not(windows))]
fn unpack(archive: &[u8]) -> Result<Vec<u8>, String> {
    let bad = |e: std::io::Error| format!("the archive is damaged: {e}");
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries().map_err(bad)? {
        let entry = entry.map_err(bad)?;
        if entry.header().entry_type().is_file()
            && entry
                .path()
                .map_err(bad)?
                .file_name()
                .is_some_and(|n| n == PROGRAM)
        {
            let mut out = vec![];
            entry.take(MAX_BYTES).read_to_end(&mut out).map_err(bad)?;
            return Ok(out);
        }
    }
    Err(format!("the archive has no {PROGRAM}"))
}

#[cfg(windows)]
fn unpack(archive: &[u8]) -> Result<Vec<u8>, String> {
    let bad = |e: zip::result::ZipError| format!("the archive is damaged: {e}");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(bad)?;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(bad)?;
        let name = entry.name().map_err(bad)?.rsplit(['/', '\\']).next() == Some(PROGRAM);
        if entry.is_file() && name {
            let mut out = vec![];
            entry
                .take(MAX_BYTES)
                .read_to_end(&mut out)
                .map_err(|e| e.to_string())?;
            return Ok(out);
        }
    }
    Err(format!("the archive has no {PROGRAM}"))
}

/// Tries the new program before it takes the place of the old one.
fn install(exe: &Path, new: &[u8], version: &str) -> Result<(), String> {
    let dir = exe.parent().ok_or("no parent directory")?;
    let io = |e: std::io::Error| format!("{}: {e}", dir.display());
    let old = std::fs::read(exe).map_err(io)?;
    let staged = dir.join(format!(
        ".tokwisp-new-{}{}",
        std::process::id(),
        std::env::consts::EXE_SUFFIX
    ));
    let result = (|| {
        std::fs::write(&staged, new).map_err(io)?;
        let mode = std::fs::metadata(exe).map_err(io)?.permissions();
        std::fs::set_permissions(&staged, mode).map_err(io)?;
        let mut c = Command::new(&staged);
        c.arg("--version");
        let says = super::agents::output(c, Duration::from_secs(20)).unwrap_or_default();
        if !says.contains(version) {
            return Err(
                "the new program does not start on this system; nothing was changed".to_string(),
            );
        }
        // `tw` may be a second copy instead of a link.
        let tw = dir.join(format!("tw{}", std::env::consts::EXE_SUFFIX));
        let copy = tw.symlink_metadata().is_ok_and(|m| m.is_file())
            && std::fs::read(&tw).is_ok_and(|b| b == old);
        if copy {
            let second = staged.with_extension("tw");
            std::fs::copy(&staged, &second).map_err(io)?;
            swap(&second, &tw).map_err(io)?;
        }
        swap(&staged, exe).map_err(io)
    })();
    let _ = std::fs::remove_file(&staged);
    result
}

#[cfg(not(windows))]
fn swap(new: &Path, old: &Path) -> std::io::Result<()> {
    std::fs::rename(new, old)
}

/// A running .exe cannot be overwritten, but it can be renamed. The renamed file is removed by the next update.
#[cfg(windows)]
fn swap(new: &Path, old: &Path) -> std::io::Result<()> {
    let aside = std::path::PathBuf::from(format!("{}.old", old.display()));
    let _ = std::fs::remove_file(&aside);
    std::fs::rename(old, &aside)?;
    std::fs::rename(new, old).inspect_err(|_| {
        let _ = std::fs::rename(&aside, old);
    })?;
    let _ = std::fs::remove_file(&aside);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_our_build() {
        let a = "a".repeat(64);
        let sums = format!("{a}  tokwisp-x86_64-apple-darwin.tar.gz\n{a}  tokwisp-0.2.0-aarch64-apple-darwin.tar.gz\n{a} *tokwisp-0.2.0-x86_64-pc-windows-gnu.zip\nshort  tokwisp-0.2.0-x86_64-unknown-linux-musl.tar.gz\n");
        assert_eq!(newest(&sums, "aarch64-apple-darwin").unwrap().0, "0.2.0");
        assert_eq!(
            newest(&sums, "x86_64-pc-windows-gnu").unwrap().1,
            "tokwisp-0.2.0-x86_64-pc-windows-gnu.zip"
        );
        assert!(newest(&sums, "x86_64-apple-darwin").is_none());
        assert!(newest(&sums, "x86_64-unknown-linux-musl").is_none());
        assert!(newer("0.10.0", "0.9.9") && !newer("0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0"));
    }
}
