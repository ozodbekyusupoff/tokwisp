//! Atomic writes, backups with a journal, and the record of what init changed.
use super::edit::Edit;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

pub const TMP_PREFIX: &str = ".tokwisp-tmp-";

pub fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read(path) {
        Ok(b) => String::from_utf8(b)
            .map(Some)
            .map_err(|_| "it is not UTF-8 text".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("it cannot be read ({e})")),
    }
}

/// Follows a symlink (dotfile managers) and keeps the file mode; new files are owner-only.
pub fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target.parent().ok_or("no parent directory")?;
    let io = |e: std::io::Error| format!("{}: {e}", target.display());
    fs::create_dir_all(dir).map_err(io)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(TMP_PREFIX)
        .tempfile_in(dir)
        .map_err(io)?;
    tmp.write_all(content).map_err(io)?;
    if let Ok(meta) = fs::metadata(&target) {
        tmp.as_file()
            .set_permissions(meta.permissions())
            .map_err(io)?;
    }
    tmp.as_file().sync_all().map_err(io)?;
    tmp.persist(&target).map_err(|e| io(e.error))?;
    Ok(())
}

fn put(path: &Path, content: Option<&str>) -> Result<(), String> {
    match content {
        Some(c) => write(path, c.as_bytes()),
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("{}: {e}", path.display())),
            _ => Ok(()),
        },
    }
}

/// What we know about a file init changed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub agent: String,
    /// Did the file exist before we first touched it?
    pub existed: bool,
    /// Its content at that time: a file under `backups/`.
    pub baseline: Option<String>,
    /// The baseline plus our entries is exactly `after`, so uninstall can put the old bytes back.
    pub exact: bool,
    pub after: String,
    /// We created the directory too, so it goes when it is empty again.
    #[serde(default)]
    pub made_dir: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub version: String,
    pub files: BTreeMap<PathBuf, Record>,
}

impl State {
    fn path(home: &Path) -> PathBuf {
        home.join("install.json")
    }
    /// A lost or broken state is not an error: our entries are recognised by their commands.
    pub fn load(home: &Path) -> State {
        fs::read(Self::path(home))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, home: &Path) -> Result<(), String> {
        write(
            &Self::path(home),
            &serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?,
        )
    }
    pub fn baseline(&self, home: &Path, path: &Path) -> Option<String> {
        let name = self.files.get(path)?.baseline.as_ref()?;
        fs::read_to_string(home.join("backups").join(name)).ok()
    }
}

pub struct Change {
    pub agent: String,
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
    pub edit: Edit,
}

#[derive(Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub action: String,
    /// pending | done | undone
    pub state: String,
    pub files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub backup: Option<String>,
    pub before_sha256: Option<String>,
    pub after_sha256: Option<String>,
    /// Goes into the state once the file is written; None removes the file from the state.
    record: Option<Record>,
}

fn save_manifest(dir: &Path, m: &Manifest) -> Result<(), String> {
    write(
        &dir.join("manifest.json"),
        &serde_json::to_vec_pretty(m).map_err(|e| e.to_string())?,
    )
}

/// Newest first.
pub fn backups(home: &Path) -> Vec<(String, Manifest)> {
    let mut all: Vec<(String, Manifest)> = fs::read_dir(home.join("backups"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|d| {
            let m = serde_json::from_slice(&fs::read(d.path().join("manifest.json")).ok()?).ok()?;
            Some((d.file_name().into_string().ok()?, m))
        })
        .collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all
}

pub fn owner_only_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(())
}

/// Backs up, journals and writes. Either every file is changed or none.
pub fn commit(home: &Path, action: &str, changes: &[Change]) -> Result<String, String> {
    let mut state = State::load(home);
    owner_only_dir(home)?;
    owner_only_dir(&home.join("backups"))?;
    let base = timestamp(std::time::SystemTime::now());
    let id = (0..)
        .map(|n| {
            if n == 0 {
                base.clone()
            } else {
                format!("{base}-{n}")
            }
        })
        .find(|id| !home.join("backups").join(id).exists())
        .unwrap_or(base);
    let dir = home.join("backups").join(&id);
    owner_only_dir(&dir)?;
    let mut entries = vec![];
    for (i, c) in changes.iter().enumerate() {
        let backup = match &c.before {
            Some(text) => {
                let name = format!(
                    "{i}-{}",
                    c.path.file_name().unwrap_or_default().to_string_lossy()
                );
                write(&dir.join(&name), text.as_bytes())?;
                Some(name)
            }
            None => None,
        };
        let before_sha256 = c.before.as_ref().map(|t| sha(t.as_bytes()));
        let ours = c.after.as_ref().filter(|t| c.edit.present(t));
        let record = ours.map(|after| {
            let after = sha(after.as_bytes());
            let mixed = c.before.as_ref().is_some_and(|t| c.edit.present(t));
            match state.files.get(&c.path) {
                Some(old) if mixed => Record {
                    exact: old.exact
                        && action == "init"
                        && before_sha256.as_ref() == Some(&old.after),
                    after,
                    ..old.clone()
                },
                _ => Record {
                    agent: c.agent.clone(),
                    existed: c.before.is_some(),
                    baseline: backup
                        .as_ref()
                        .filter(|_| !mixed)
                        .map(|b| format!("{id}/{b}")),
                    exact: !mixed,
                    after,
                    made_dir: !c.path.parent().is_some_and(Path::exists),
                },
            }
        });
        entries.push(Entry {
            path: c.path.clone(),
            backup,
            before_sha256,
            after_sha256: c.after.as_ref().map(|t| sha(t.as_bytes())),
            record,
        });
    }
    let mut manifest = Manifest {
        version: env!("CARGO_PKG_VERSION").into(),
        action: action.into(),
        state: "pending".into(),
        files: entries,
    };
    save_manifest(&dir, &manifest)?;
    for (i, c) in changes.iter().enumerate() {
        // The agent itself may have written the file since we read it.
        let step = read(&c.path).and_then(|now| {
            if now == c.before {
                put(&c.path, c.after.as_deref())
            } else {
                Err(format!(
                    "{} changed while TokWisp was working; run the command again",
                    c.path.display()
                ))
            }
        });
        if let Err(e) = step {
            for done in changes[..i].iter().rev() {
                put(&done.path, done.before.as_deref())?;
            }
            manifest.state = "undone".into();
            save_manifest(&dir, &manifest)?;
            return Err(e);
        }
    }
    for c in changes.iter().filter(|c| c.after.is_none()) {
        if let (Some(dir), true) = (
            c.path.parent(),
            state.files.get(&c.path).is_some_and(|r| r.made_dir),
        ) {
            let _ = fs::remove_dir(dir); // fails, as it should, when something else is in it
        }
    }
    finish(home, &dir, &mut manifest, &mut state)?;
    Ok(id)
}

/// Copies the records of files that were really written into the state and closes the journal.
fn finish(home: &Path, dir: &Path, m: &mut Manifest, state: &mut State) -> Result<(), String> {
    for e in &m.files {
        let now = read(&e.path).ok().flatten().map(|t| sha(t.as_bytes()));
        if now == e.after_sha256 {
            match &e.record {
                Some(r) => state.files.insert(e.path.clone(), r.clone()),
                None => state.files.remove(&e.path),
            };
        }
    }
    state.version = env!("CARGO_PKG_VERSION").into();
    state.save(home)?;
    m.state = "done".into();
    save_manifest(dir, m)
}

/// Closes journals of runs that were killed half-way. The caller then plans again, which completes the work.
pub fn recover(home: &Path) -> Result<bool, String> {
    let mut found = false;
    for (id, mut m) in backups(home)
        .into_iter()
        .rev()
        .filter(|(_, m)| m.state == "pending")
    {
        found = true;
        for e in &m.files {
            let real = fs::canonicalize(&e.path).unwrap_or_else(|_| e.path.clone());
            for f in real
                .parent()
                .and_then(|d| fs::read_dir(d).ok())
                .into_iter()
                .flatten()
                .flatten()
            {
                if f.file_name().to_string_lossy().starts_with(TMP_PREFIX) {
                    let _ = fs::remove_file(f.path());
                }
            }
        }
        finish(
            home,
            &home.join("backups").join(id),
            &mut m,
            &mut State::load(home),
        )?;
    }
    Ok(found)
}

/// Only one installer at a time. Held until the returned file is dropped.
pub fn lock(home: &Path) -> Result<fs::File, String> {
    owner_only_dir(home)?;
    let path = home.join("install.lock");
    let file = fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    file.try_lock()
        .map_err(|_| "another tokwisp installer is running".to_string())?;
    Ok(file)
}

/// UTC, sortable: 20261227-103000
fn timestamp(t: std::time::SystemTime) -> String {
    let secs = t
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, s) = (secs / 86400, secs % 86400);
    // Civil date from days since 1970-01-01, with years that start in March.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let y = yoe + era * 400 + u64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn timestamps() {
        assert_eq!(timestamp(UNIX_EPOCH), "19700101-000000");
        assert_eq!(
            timestamp(UNIX_EPOCH + Duration::from_secs(951_782_400)),
            "20000229-000000"
        );
        assert_eq!(
            timestamp(UNIX_EPOCH + Duration::from_secs(1_798_367_845)),
            "20261227-103725"
        );
    }

    #[test]
    fn a_failed_write_undoes_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, a) = (tmp.path().join("home"), tmp.path().join("a.json"));
        fs::write(&a, "{}").unwrap();
        fs::write(tmp.path().join("file"), "").unwrap();
        let change = |path: PathBuf, before: Option<&str>| Change {
            agent: "x".into(),
            path,
            before: before.map(Into::into),
            after: Some("new".into()),
            edit: Edit::Owned("new".into()),
        };
        // The second path is below a regular file, so it cannot be created.
        let err = commit(
            &home,
            "init",
            &[
                change(a.clone(), Some("{}")),
                change(tmp.path().join("file/b"), None),
            ],
        );
        assert!(err.is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "{}");
        assert_eq!(backups(&home)[0].1.state, "undone");
        assert!(State::load(&home).files.is_empty());
    }
}
