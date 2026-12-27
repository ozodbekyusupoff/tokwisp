//! Installer commands. main.rs calls each with the arguments after the command name.
mod agents;
mod doctor;
mod edit;
mod files;
mod update;

pub use agents::on_path;
pub use doctor::doctor;
pub use update::update;

use agents::Agent;
use edit::{Edit, Statusline};
use files::{Change, State};
use serde_json::json;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use tokwisp_store::{home, Config};

/// Flags the commands take. Anything else is a usage error (exit code 2).
#[derive(Default)]
struct Args {
    flags: Vec<String>,
    agent: Option<Vec<String>>,
    words: Vec<String>,
}

impl Args {
    fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }
}

fn parse(args: &[String], usage: &str, allowed: &[&str], words: usize) -> Result<Args, i32> {
    let mut out = Args::default();
    let mut it = args.iter();
    let fail = |m: String| {
        eprintln!("{m}\nusage: tokwisp {usage}");
        Err(2)
    };
    while let Some(a) = it.next() {
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        match name {
            "--help" | "-h" => {
                println!("usage: tokwisp {usage}");
                return Err(0);
            }
            "-y" if allowed.contains(&"--yes") => out.flags.push("--yes".into()),
            "--agent" if allowed.contains(&"--agent") => {
                let Some(v) = inline.or_else(|| it.next().cloned()) else {
                    return fail("--agent needs a list, for example --agent claude,codex".into());
                };
                out.agent = Some(
                    v.split(',')
                        .map(|s| agent_id(s.trim()))
                        .filter(|s| !s.is_empty())
                        .collect(),
                );
            }
            _ if inline.is_none() && allowed.contains(&name) => out.flags.push(name.into()),
            _ if !name.starts_with('-') && out.words.len() < words => out.words.push(a.clone()),
            _ => return fail(format!("unknown argument: {a}")),
        }
    }
    Ok(out)
}

fn report(result: Result<i32, String>) -> i32 {
    result.unwrap_or_else(|e| {
        eprintln!("tokwisp: {e}");
        1
    })
}

/// `~/...` for display.
fn short(path: &Path) -> String {
    match path.strip_prefix(agents::user_home()) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

fn ask(question: &str) -> bool {
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).is_ok()
        && matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
}

/// --yes, or a yes typed on a terminal. Without either nothing may be changed.
fn confirmed(args: &Args, question: &str) -> bool {
    if args.has("--yes") {
        return true;
    }
    if !std::io::stdin().is_terminal() {
        println!("Nothing was changed. Run it again with --yes to apply.");
        return false;
    }
    let yes = ask(question);
    if !yes {
        println!("Nothing was changed.");
    }
    yes
}

/// A run that cannot change anything: it takes no lock and creates no data directory.
fn preview(args: &Args) -> bool {
    args.has("--dry-run") || !(args.has("--yes") || std::io::stdin().is_terminal())
}

/// The names other TokWisp commands and the documentation use are accepted too.
fn agent_id(name: &str) -> String {
    let name = name.to_lowercase();
    match name.as_str() {
        "claude-code" => "claude".into(),
        "gemini-cli" => "gemini".into(),
        "copilot" => "vscode".into(),
        _ => name,
    }
}

const AGENT_IDS: &str = "claude, codex, cursor, gemini, opencode, vscode";

fn selected(all: Vec<Agent>, wanted: &Option<Vec<String>>) -> Result<Vec<Agent>, String> {
    let Some(wanted) = wanted else {
        return Ok(all.into_iter().filter(|a| a.detected).collect());
    };
    for w in wanted {
        match all.iter().find(|a| a.id == w) {
            None => return Err(format!("unknown agent \"{w}\"; known: {AGENT_IDS}")),
            Some(a) if !a.detected => {
                return Err(format!("{} was not found on this computer", a.name))
            }
            _ => {}
        }
    }
    Ok(all
        .into_iter()
        .filter(|a| wanted.iter().any(|w| w == a.id))
        .collect())
}

struct Planned {
    change: Change,
    lines: Vec<String>,
}

/// What has to change so that this agent uses TokWisp.
fn plan(home: &Path, agent: &Agent) -> Result<Vec<Planned>, String> {
    let state = State::load(home);
    let mut out = vec![];
    for (path, edit) in &agent.files {
        let fail = |e| {
            format!(
                "{}: {e}. This agent was left alone; fix the file and run `tokwisp init` again.",
                short(path)
            )
        };
        let before = files::read(path).map_err(fail)?;
        let text = before.as_deref().unwrap_or("");
        if agent.plugin && before.is_none() {
            continue;
        }
        // The plugin brings hooks and MCP itself: ours would run everything twice. Only the status line is missing in it.
        let is_settings = agent.id == "claude" && path.ends_with("settings.json");
        let (after, lines) = if agent.plugin && !is_settings {
            let old = state.baseline(home, path);
            let existed = state.files.get(path).is_none_or(|r| r.existed);
            (
                edit.remove(text, old.as_deref(), existed, None)
                    .map_err(fail)?,
                vec!["remove our entries (the plugin has them)".into()],
            )
        } else {
            let mut lines = edit.describe();
            if agent.plugin && text.contains(" hook claude-code ") {
                lines.push("remove our hooks (the plugin has them)".into());
            }
            (Some(edit.apply(text).map_err(fail)?), lines)
        };
        if after != before && !(before.is_none() && after.as_deref() == Some("")) {
            out.push(Planned {
                change: Change {
                    agent: agent.id.into(),
                    path: path.clone(),
                    before,
                    after,
                    edit: edit.clone(),
                },
                lines,
            });
        }
    }
    Ok(out)
}

pub fn init(args: &[String]) -> i32 {
    let usage = "init [--agent claude,codex,...] [--yes] [--dry-run] [--statusline]";
    let args = match parse(
        args,
        usage,
        &["--yes", "--dry-run", "--statusline", "--agent"],
        0,
    ) {
        Ok(a) => a,
        Err(code) => return code,
    };
    report(run_init(&args))
}

fn run_init(args: &Args) -> Result<i32, String> {
    let home = home();
    let bin = agents::binary()?;
    let dry = args.has("--dry-run");
    let _lock = if preview(args) {
        None
    } else {
        Some(files::lock(&home)?)
    };
    if !preview(args) && files::recover(&home)? {
        println!("An earlier run was interrupted; finishing it.");
    }

    // An existing status line is only replaced with consent, and then its output stays in front of ours.
    let ours = format!("{} statusline", agents::quoted(&bin));
    let settings = agents::claude_dir().join("settings.json");
    let previous = files::read(&settings)
        .ok()
        .flatten()
        .and_then(|t| edit::foreign_statusline(&t));
    let claude_wanted = args
        .agent
        .as_ref()
        .is_none_or(|a| a.iter().any(|x| x == "claude"));
    let replace = claude_wanted
        && previous.as_ref().is_some_and(|p| {
            args.has("--statusline")
                || (!dry
                    && !args.has("--yes")
                    && std::io::stdin().is_terminal()
                    && ask(&format!(
                        "Claude Code already has a status line ({p}).\nShow TokWisp next to it?"
                    )))
        });
    let statusline = if replace {
        Statusline::Replace(ours)
    } else {
        Statusline::IfFree(ours)
    };

    let agents = selected(agents::all(&bin, true, statusline), &args.agent)?;
    if agents.is_empty() {
        println!("No supported agent was found ({AGENT_IDS}).");
        return Ok(1);
    }
    let mut code = 0;
    let mut changes = vec![];
    println!("TokWisp {} at {}\n", env!("CARGO_PKG_VERSION"), short(&bin));
    for a in &agents {
        print!("{}{}: ", a.name, a.version_text());
        if let Some(why) = a.too_old() {
            println!("skipped. {why}");
            code = 1;
            continue;
        }
        match plan(&home, a) {
            Err(e) => {
                println!("skipped. {e}");
                code = 1;
            }
            Ok(p) if p.is_empty() => println!("already connected"),
            Ok(p) => {
                println!("{} file(s) to change", p.len());
                for x in p {
                    println!(
                        "  {}{}",
                        short(&x.change.path),
                        if x.change.before.is_none() {
                            " (new)"
                        } else {
                            ""
                        }
                    );
                    x.lines.iter().for_each(|l| println!("    {l}"));
                    changes.push(x.change);
                }
            }
        }
        if a.plugin {
            println!(
                "  The TokWisp plugin is active here, so its hooks are used and none are added."
            );
        }
    }
    if let (Some(p), false, true) = (&previous, replace, claude_wanted) {
        println!("\nYour own Claude Code status line stays: {p}\n  To show TokWisp next to it: tokwisp init --statusline");
    }
    if changes.is_empty() {
        println!("\nNothing to change.");
        return Ok(code);
    }
    println!(
        "\nEvery file is backed up in {} first. Undo: tokwisp uninstall",
        short(&home.join("backups"))
    );
    if dry {
        println!("Dry run: nothing was changed.");
        return Ok(code);
    }
    if !confirmed(args, "Apply these changes?") {
        return Ok(code);
    }
    let id = commit(&home, "init", &changes)?;
    println!("\nDone. Backup: {id}");
    println!("Restart the agents that are open now. Check with: tokwisp doctor");
    if changes
        .iter()
        .any(|c| c.path.ends_with("hooks.json") && c.agent == "codex")
    {
        println!("Codex asks for your trust first: open /hooks in Codex and approve TokWisp. Until then it skips the hook.");
    }
    Ok(code)
}

/// Every file that has something of ours in it, with the change that takes it out.
fn removals(home: &Path, wanted: &Option<Vec<String>>) -> (Vec<Change>, Vec<String>) {
    let state = State::load(home);
    let bin = agents::binary().unwrap_or_else(|_| PathBuf::from("tokwisp"));
    let chain = Config::load(None).ok().and_then(|c| c.statusline.chain);
    let (mut changes, mut errors) = (vec![], vec![]);
    let mut candidates: Vec<(String, PathBuf, Edit)> = vec![];
    for a in agents::all(&bin, false, Statusline::Keep) {
        for (path, edit) in a.files {
            candidates.push((a.id.into(), path, edit));
        }
    }
    // Files from an earlier init under other settings (another CODEX_HOME, opencode.json next to a new opencode.jsonc...).
    for (path, r) in &state.files {
        if !candidates.iter().any(|c| c.1 == *path) {
            let same_name = candidates
                .iter()
                .find(|c| c.0 == r.agent && c.1.extension() == path.extension());
            if let Some(edit) = candidates
                .iter()
                .find(|c| c.0 == r.agent && c.1.file_name() == path.file_name())
                .or(same_name)
                .map(|c| c.2.clone())
            {
                candidates.push((r.agent.clone(), path.clone(), edit));
            }
        }
    }
    for (agent, path, edit) in candidates {
        if wanted.as_ref().is_some_and(|w| !w.contains(&agent)) {
            continue;
        }
        let record = state.files.get(&path);
        let step = files::read(&path).and_then(|before| {
            let Some(text) = &before else { return Ok(None) };
            if !edit.present(text) {
                return Ok(None);
            }
            let old = state.baseline(home, &path);
            let untouched =
                record.is_some_and(|r| r.exact && r.after == files::sha(text.as_bytes()));
            let after = if untouched && (old.is_some() || record.is_some_and(|r| !r.existed)) {
                old
            } else {
                let previous = chain
                    .clone()
                    .or_else(|| edit::foreign_statusline(old.as_deref()?));
                edit.remove(
                    text,
                    old.as_deref(),
                    record.is_none_or(|r| r.existed),
                    previous.as_deref(),
                )?
            };
            Ok(Some(Change {
                agent,
                path: path.clone(),
                before,
                after,
                edit,
            }))
        });
        match step {
            Ok(c) => changes.extend(c),
            Err(e) => errors.push(format!(
                "{}: {e}; remove the tokwisp entries by hand",
                short(&path)
            )),
        }
    }
    (changes, errors)
}

pub fn uninstall(args: &[String]) -> i32 {
    let args = match parse(
        args,
        "uninstall [--agent a,b] [--yes] [--dry-run] [--purge]",
        &["--yes", "--dry-run", "--purge", "--agent"],
        0,
    ) {
        Ok(a) => a,
        Err(code) => return code,
    };
    report(run_uninstall(&args))
}

fn run_uninstall(args: &Args) -> Result<i32, String> {
    let home = home();
    let purge = args.has("--purge");
    if purge {
        if args.agent.is_some() {
            return Err("--purge removes everything, so it cannot be used with --agent".into());
        }
        if home.exists() {
            purgeable(&home)?;
        }
    }
    if let Some(bad) = args
        .agent
        .iter()
        .flatten()
        .find(|a| !AGENT_IDS.split(", ").any(|x| x == *a))
    {
        return Err(format!("unknown agent \"{bad}\"; known: {AGENT_IDS}"));
    }
    let dry = args.has("--dry-run");
    let lock = if preview(args) {
        None
    } else {
        Some(files::lock(&home)?)
    };
    if !preview(args) {
        files::recover(&home)?;
    }
    let (changes, errors) = removals(&home, &args.agent);
    for c in &changes {
        println!(
            "{}  {}",
            short(&c.path),
            if c.after.is_none() {
                "delete (created by TokWisp)"
            } else {
                "take out the TokWisp entries"
            }
        );
    }
    errors.iter().for_each(|e| eprintln!("{e}"));
    let code = i32::from(!errors.is_empty());
    if purge {
        println!(
            "{}  delete with all history, stored outputs, memory and backups",
            short(&home)
        );
    }
    if changes.is_empty() && !purge {
        println!("No TokWisp entries found.");
        return Ok(code);
    }
    if dry {
        println!("Dry run: nothing was changed.");
        return Ok(code);
    }
    if !confirmed(args, "Continue?") {
        return Ok(code);
    }
    if !changes.is_empty() {
        let id = commit(&home, "uninstall", &changes)?;
        if !purge {
            println!("Done. Backup: {id}");
        }
    }
    if purge && code == 0 {
        drop(lock);
        let mut others = vec![];
        for entry in std::fs::read_dir(&home)
            .map_err(|e| format!("{}: {e}", home.display()))?
            .flatten()
        {
            let (path, name) = (
                entry.path(),
                entry.file_name().to_string_lossy().into_owned(),
            );
            if !is_data(&name) {
                others.extend((name != PROGRAMS).then_some(name));
                continue;
            }
            let gone = match entry.file_type() {
                Ok(t) if t.is_dir() => std::fs::remove_dir_all(&path),
                _ => std::fs::remove_file(&path),
            };
            gone.map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let _ = std::fs::remove_dir(&home); // stays when the program or something of others is in it
        println!("Deleted the data in {}", short(&home));
        if !others.is_empty() {
            println!("Not from TokWisp, so still there: {}", others.join(", "));
        }
    } else if purge {
        println!(
            "{} was kept because some files still need attention.",
            short(&home)
        );
    }
    if args.agent.is_none() {
        let me = agents::binary()?;
        println!(
            "The program itself is still at {}. Delete it to remove TokWisp completely.",
            short(&me)
        );
    }
    Ok(code)
}

/// Writes the changes, and keeps the command of the user's own status line exactly as long as ours is in its place.
fn commit(home: &Path, action: &str, changes: &[Change]) -> Result<String, String> {
    let set = |chain: Option<String>| -> Result<(), String> {
        let mut config = Config::load(None)?;
        if config.statusline.chain != chain {
            config.statusline.chain = chain;
            config.save()?;
        }
        Ok(())
    };
    let ours = |text: &Option<String>| text.as_deref().is_some_and(edit::our_statusline);
    let mut forget = false;
    if let Some(c) = changes
        .iter()
        .find(|c| c.agent == "claude" && c.path.ends_with("settings.json"))
    {
        let previous = c
            .before
            .as_deref()
            .and_then(edit::foreign_statusline)
            .filter(|_| ours(&c.after));
        forget = previous.is_none() && !(ours(&c.before) && ours(&c.after));
        if previous.is_some() {
            set(previous)?; // first, so that an interruption cannot lose it
        }
    }
    let id = files::commit(home, action, changes)?;
    if forget {
        let _ = set(None); // settings that cannot be read hold nothing that is used
    }
    Ok(id)
}

/// The npx launcher puts the program itself into this folder of the data directory.
const PROGRAMS: &str = "bin";

/// What TokWisp itself puts into its data directory.
fn is_data(name: &str) -> bool {
    matches!(name, "backups" | "index" | "install.json" | "install.lock")
        || ["config.json", "tokwisp.db", files::TMP_PREFIX]
            .iter()
            .any(|p| name.starts_with(p))
}

/// Guards against TOKWISP_HOME pointing at something that is not ours.
fn purgeable(home: &Path) -> Result<(), String> {
    let real = home
        .canonicalize()
        .map_err(|e| format!("{}: {e}", home.display()))?;
    let user = agents::user_home().canonicalize().unwrap_or_default();
    let known = real.ends_with(".tokwisp")
        || ["install.json", "tokwisp.db"]
            .iter()
            .any(|f| real.join(f).exists());
    if user.starts_with(&real) || !known {
        return Err(format!(
            "{} does not look like a TokWisp data directory; it was not deleted",
            home.display()
        ));
    }
    Ok(())
}

pub fn rollback(args: &[String]) -> i32 {
    let args = match parse(
        args,
        "rollback [backup] [--yes] [--dry-run]",
        &["--yes", "--dry-run"],
        1,
    ) {
        Ok(a) => a,
        Err(code) => return code,
    };
    report(run_rollback(&args))
}

fn run_rollback(args: &Args) -> Result<i32, String> {
    let home = home();
    let dry = args.has("--dry-run");
    let _lock = if preview(args) {
        None
    } else {
        Some(files::lock(&home)?)
    };
    if !preview(args) {
        files::recover(&home)?;
    }
    let all = files::backups(&home);
    let found = match args.words.first() {
        Some(id) => all.iter().find(|(x, _)| x == id),
        None => all.iter().find(|(_, m)| m.state == "done"),
    };
    let Some((id, manifest)) = found else {
        println!("No such backup. Available:");
        all.iter()
            .for_each(|(id, m)| println!("  {id}  {}  {} file(s)", m.action, m.files.len()));
        return Ok(1);
    };
    let agents = agents::all(&agents::binary()?, false, Statusline::Keep);
    let mut changes = vec![];
    println!("Backup {id}, made before: {}", manifest.action);
    for e in &manifest.files {
        let after = match &e.backup {
            Some(name) => {
                let file = home.join("backups").join(id).join(name);
                let text = files::read(&file)?.ok_or(format!("{} is missing", file.display()))?;
                if Some(files::sha(text.as_bytes())) != e.before_sha256 {
                    return Err(format!(
                        "{} is damaged (its checksum does not match)",
                        file.display()
                    ));
                }
                Some(text)
            }
            None => None,
        };
        let before = files::read(&e.path)?;
        if before == after {
            continue;
        }
        let edited = before.as_ref().map(|t| files::sha(t.as_bytes())) != e.after_sha256;
        println!(
            "  {}  {}{}",
            short(&e.path),
            if after.is_some() { "restore" } else { "delete" },
            if edited {
                "  (changed since: those later edits go away, a copy is kept)"
            } else {
                ""
            }
        );
        let known = agents
            .iter()
            .flat_map(|a| a.files.iter().map(move |f| (a.id, f)));
        let (agent, edit) = known
            .filter(|(_, f)| f.0 == e.path)
            .map(|(id, f)| (id.to_string(), f.1.clone()))
            .next()
            .unwrap_or((String::new(), Edit::Json(Default::default())));
        changes.push(Change {
            agent,
            path: e.path.clone(),
            before,
            after,
            edit,
        });
    }
    if changes.is_empty() {
        println!("Everything already is as in that backup.");
        return Ok(0);
    }
    if dry {
        println!("Dry run: nothing was changed.");
        return Ok(0);
    }
    if !confirmed(args, "Restore?") {
        return Ok(0);
    }
    let new = commit(&home, "rollback", &changes)?;
    println!("Done. The state before this rollback is saved as {new}.");
    Ok(0)
}

/// "connected" | "outdated" | "plugin" | "not connected" | "broken: ..."
fn wiring(home: &Path, a: &Agent) -> String {
    let present = a
        .files
        .iter()
        .any(|(p, e)| files::read(p).ok().flatten().is_some_and(|t| e.present(&t)));
    match plan(home, a) {
        Err(e) => format!("broken: {e}"),
        Ok(p) if p.is_empty() => if a.plugin { "plugin" } else { "connected" }.into(),
        Ok(_) if present || a.plugin => "outdated".into(),
        Ok(_) => "not connected".into(),
    }
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != PROGRAMS)
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

pub fn status(args: &[String]) -> i32 {
    let args = match parse(args, "status [--json]", &["--json"], 0) {
        Ok(a) => a,
        Err(code) => return code,
    };
    report((|| {
        let home = home();
        let config = Config::load(None)?;
        let agents = agents::all(&agents::binary()?, false, Statusline::Keep);
        let wired: Vec<(&Agent, String)> = agents
            .iter()
            .filter(|a| a.detected)
            .map(|a| (a, wiring(&home, a)))
            .collect();
        let bytes = dir_size(&home);
        if args.has("--json") {
            let list: Vec<_> = wired
                .iter()
                .map(|(a, w)| json!({"id": a.id, "name": a.name, "state": w}))
                .collect();
            println!(
                "{}",
                json!({"version": env!("CARGO_PKG_VERSION"), "enabled": config.enabled, "mode": config.mode,
                "home": home, "store_bytes": bytes, "agents": list})
            );
        } else {
            println!(
                "TokWisp {}  {}  mode {}",
                env!("CARGO_PKG_VERSION"),
                if config.enabled { "on" } else { "off" },
                config.mode
            );
            println!("Data  {}  {:.1} MB", short(&home), bytes as f64 / 1e6);
            wired
                .iter()
                .for_each(|(a, w)| println!("{:<18} {w}", a.name));
            if wired.iter().all(|(_, w)| w == "not connected") {
                println!("Connect your agents with: tokwisp init");
            }
        }
        Ok(0)
    })())
}

/// `tokwisp enable` passes ["on"], `tokwisp disable` passes ["off"], each followed by the user's flags.
pub fn enable(args: &[String]) -> i32 {
    let args = match parse(args, "enable | disable", &[], 1) {
        Ok(a) => a,
        Err(code) => return code,
    };
    let on = args.words.first().is_none_or(|w| w != "off");
    report((|| {
        let mut config = Config::load(None)?;
        config.enabled = on;
        config.save()?;
        println!(
            "{}",
            if on {
                "TokWisp is on."
            } else {
                "TokWisp is off: hooks pass everything through unchanged. Turn it on with: tokwisp enable"
            }
        );
        Ok(0)
    })())
}
