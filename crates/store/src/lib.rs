//! Everything TokWisp keeps on disk. One SQLite file (WAL) under the data dir, owner-only permissions.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

mod analytics;
mod config;
mod db;
mod demo;
mod pricing;
mod redact;
pub use redact::redact;

/// $TOKWISP_HOME, or ~/.tokwisp.
pub fn home() -> PathBuf {
    match std::env::var_os("TOKWISP_HOME") {
        Some(h) if !h.is_empty() => h.into(),
        _ => std::env::home_dir().unwrap_or_default().join(".tokwisp"),
    }
}

/// Creates a directory only its owner can enter. An existing one keeps its permissions.
fn private_dir(dir: &Path) -> Result<(), String> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

fn private_file() -> std::fs::OpenOptions {
    let mut o = std::fs::OpenOptions::new();
    o.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

fn ensure_home() -> Result<PathBuf, String> {
    let dir = home();
    private_dir(&dir)?;
    // Our own directory may have been made by an installer with looser permissions.
    #[cfg(unix)]
    if dir.file_name().is_some_and(|n| n == ".tokwisp") {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(dir)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Schema version, for migrations.
    pub version: u32,
    pub enabled: bool,
    /// safe | balanced | aggressive | extreme | auto
    pub mode: String,
    /// `extreme` works only after this explicit opt-in.
    pub extreme_opt_in: bool,
    /// Outputs below this many estimated tokens pass through untouched.
    pub min_tokens: usize,
    /// Originals are deleted after this many days / when the store grows beyond this size.
    pub retention_days: u32,
    pub max_store_mb: u32,
    pub memory_days: u32,
    pub redact: bool,
    /// Commands (first words) never compressed.
    pub exclude: Vec<String>,
    /// never | auto | always: when a hook may rewrite a noisy command to `tokwisp run -- ...`.
    /// Off by default: a deny rule from the agent's command line or a server is invisible to a hook and would not see the rewritten command.
    pub wrap: String,
    pub statusline: StatusLine,
    pub dashboard_port: u16,
    /// Path of a user pricing.json merged over the bundled one.
    pub pricing_override: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatusLine {
    /// minimal | compact | detailed
    pub style: String,
    /// wisp | mono | none
    pub theme: String,
    pub ascii: bool,
    /// The user's previous status line command; its output is kept in front of ours.
    pub chain: Option<String>,
}

/// Stable id of the project that contains `cwd` (git root, else cwd): "<dirname>-<8 hex of path hash>".
pub fn project_id(cwd: &Path) -> String {
    let root = project_root(cwd);
    let name: String = root
        .file_name()
        .map_or("root".into(), |n| n.to_string_lossy())
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let hash = Sha256::digest(root.as_os_str().as_encoded_bytes());
    format!(
        "{name}-{:02x}{:02x}{:02x}{:02x}",
        hash[0], hash[1], hash[2], hash[3]
    )
}
pub fn project_root(cwd: &Path) -> PathBuf {
    let cwd = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    // `.git` is a file in worktrees and submodules.
    let root = cwd.ancestors().find(|d| d.join(".git").exists());
    root.unwrap_or(&cwd).to_path_buf()
}

/// How sure we are that the saving reached the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reach {
    /// The integration replaced the text before inference.
    Model,
    /// Text was printed by our CLI; whether a model read it is unknown.
    Printed,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Event {
    pub id: i64,
    /// Unix milliseconds.
    pub ts: i64,
    pub session: String,
    pub project: String,
    pub agent: String,
    pub model: Option<String>,
    /// hook | mcp | run | expand
    pub source: String,
    /// Tool or command family: "Bash:npm test", "Read", "tw_outline"...
    pub tool: String,
    pub kind: String,
    pub mode: String,
    pub reach: Option<Reach>,
    pub original_tokens: i64,
    pub optimized_tokens: i64,
    /// Tokens TokWisp itself added: marker lines, expansions, hook context, schemas.
    pub overhead_tokens: i64,
    /// "exact" | "estimate"
    pub method: String,
    pub latency_us: i64,
    pub reference: Option<String>,
    /// technique -> estimated tokens saved
    pub techniques: std::collections::BTreeMap<String, i64>,
    /// The agent's id of the tool call and the text block in it. A session records each one once, however many copies of the
    /// hook are installed. Only written, never read back.
    #[serde(skip)]
    pub call: Option<String>,
}

/// One provider-reported model response.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Usage {
    pub session: String,
    pub message_id: String,
    pub ts: i64,
    pub project: String,
    pub agent: String,
    pub provider: String,
    pub model: String,
    /// Prompt tokens that were neither read from nor written to a cache.
    pub input: i64,
    /// Everything billed as output, thinking included.
    pub output: i64,
    pub cache_read: i64,
    /// Also the only write tier of providers with a single one, and OpenAI's 30 minute writes.
    pub cache_write_5m: i64,
    pub cache_write_1h: i64,
    /// The thinking part of `output`, when the provider reports it.
    pub reasoning: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub project: Option<String>,
    pub model: Option<String>,
    pub agent: Option<String>,
    pub session: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Memory {
    pub id: i64,
    pub kind: String,
    pub text: String,
    pub created: i64,
    pub expires: Option<i64>,
}

impl Usage {
    /// Everything the model read for this response, cached or not.
    fn prompt(&self) -> i64 {
        self.input + self.cache_read + self.cache_write_5m + self.cache_write_1h
    }
}

/// Safe to open from many processes at once (busy timeout, WAL). Opening never blocks a hook for more than 200 ms.
pub struct Store {
    conn: rusqlite::Connection,
    path: PathBuf,
}

/// packages/pricing/pricing.json, embedded, plus the user's override.
#[derive(Clone, Debug)]
pub struct Pricing {
    pub data: serde_json::Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write_5m: Option<f64>,
    pub cache_write_1h: Option<f64>,
}
