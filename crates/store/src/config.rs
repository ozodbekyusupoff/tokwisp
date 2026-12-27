use crate::{ensure_home, home, Config, StatusLine};
use serde::Deserialize;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

/// Bump when a field changes meaning, and convert older files in [`migrate`].
const VERSION: u32 = 1;
const MODES: [&str; 5] = ["safe", "balanced", "aggressive", "extreme", "auto"];

impl Default for Config {
    fn default() -> Self {
        Config {
            version: VERSION,
            enabled: true,
            mode: "balanced".into(),
            extreme_opt_in: false,
            min_tokens: 200,
            retention_days: 14,
            max_store_mb: 512,
            memory_days: 90,
            redact: true,
            exclude: vec![],
            wrap: "never".into(),
            statusline: StatusLine::default(),
            dashboard_port: 7420,
            pricing_override: None,
        }
    }
}

impl Default for StatusLine {
    fn default() -> Self {
        StatusLine {
            style: "compact".into(),
            theme: "wisp".into(),
            ascii: false,
            chain: None,
        }
    }
}

/// All a repository may change. It is untrusted, so anything else in the file is an error.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectConfig {
    enabled: Option<bool>,
    mode: Option<String>,
    min_tokens: Option<usize>,
    #[serde(default)]
    exclude: Vec<String>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    // A pipe or an endless device in a cloned repository must not hang a hook.
    if !meta.is_file() || meta.len() > 1 << 20 {
        return Err(format!("{}: not a config file", path.display()));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Looks at the version before the fields: a newer file may have fields this TokWisp does not know.
fn migrate(file: serde_json::Value) -> Result<Config, String> {
    if let Some(v) = file["version"].as_u64().filter(|v| *v > VERSION as u64) {
        return Err(format!(
            "config.json has version {v}, this TokWisp knows {VERSION}: run `tokwisp update`"
        ));
    }
    // Version 1 is the first one, so there is nothing to convert yet.
    let mut c: Config = serde_json::from_value(file).map_err(|e| format!("config.json: {e}"))?;
    c.version = VERSION;
    Ok(c)
}

fn check(c: &Config) -> Result<(), String> {
    let one_of = |name: &str, value: &str, allowed: &[&str]| {
        if allowed.contains(&value) {
            Ok(())
        } else {
            Err(format!(
                "{name}: \"{value}\" is not one of {}",
                allowed.join(", ")
            ))
        }
    };
    one_of("mode", &c.mode, &MODES)?;
    one_of("wrap", &c.wrap, &["never", "auto", "always"])?;
    one_of(
        "statusline.style",
        &c.statusline.style,
        &["minimal", "compact", "detailed"],
    )?;
    one_of(
        "statusline.theme",
        &c.statusline.theme,
        &["wisp", "mono", "none"],
    )?;
    if c.retention_days == 0 || c.max_store_mb == 0 || c.memory_days == 0 {
        return Err("retention_days, max_store_mb and memory_days must be at least 1".into());
    }
    Ok(())
}

impl Config {
    /// Global config merged with <project>/.tokwisp.json (project may only set mode, min_tokens, exclude, enabled; it can never opt in to extreme).
    ///
    /// `extreme` without the opt-in becomes `aggressive`. A project's `exclude` adds to the global list.
    pub fn load(project: Option<&Path>) -> Result<Self, String> {
        let mut c = match read(&home().join("config.json"))? {
            Some(file) => migrate(file)?,
            None => Config::default(),
        };
        if let Some(dir) = project {
            if let Some(p) = read::<ProjectConfig>(&dir.join(".tokwisp.json"))? {
                c.enabled &= p.enabled.unwrap_or(true);
                c.mode = p.mode.unwrap_or(c.mode);
                c.min_tokens = p.min_tokens.unwrap_or(c.min_tokens);
                c.exclude.extend(p.exclude);
            }
        }
        check(&c)?;
        if c.mode == "extreme" && !c.extreme_opt_in {
            c.mode = "aggressive".into();
        }
        Ok(c)
    }

    /// Atomic write.
    pub fn save(&self) -> Result<(), String> {
        check(self)?;
        if self.mode == "extreme" && !self.extreme_opt_in {
            return Err("mode extreme needs extreme_opt_in = true first".into());
        }
        let dir = ensure_home()?;
        let path = dir.join("config.json");
        // Unique per call: two threads of the dashboard may save at once.
        static SAVES: AtomicU32 = AtomicU32::new(0);
        let n = SAVES.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!("config.json.{}-{n}.tmp", std::process::id()));
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let write = || {
            let _ = std::fs::remove_file(&tmp);
            let mut f = crate::private_file().create_new(true).open(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.write_all(b"\n")?;
            f.sync_all()?;
            std::fs::rename(&tmp, &path)
        };
        write().map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("{}: {e}", path.display())
        })
    }
}
