//! `tokwisp` (also installed as `tw`): one binary for the command line, the agent hooks, the MCP server and the dashboard.
mod bench;
mod cmd;
mod dashboard;
mod hook;
mod install;
mod mcp;
mod report;
mod run;
mod statusline;
mod transcript;

const HELP: &str = "\
TokWisp: fewer tokens, same intelligence.

Usage: tokwisp <command>        (tw is the same program)

Set up
  init [--agent a,b] [--yes] [--dry-run] [--statusline]
                                           connect your coding agents; --statusline also
                                           where you already have a status line of your own
  status, doctor                           what is connected, and whether it works
  enable, disable                          switch everything on or off
  update, uninstall, rollback              newer version, remove, restore a config backup

Results
  stats [--today|--week|--month|--all] [--project [id]] [--session id] [--cost]
  report [--session id]                    one session in detail
  dashboard [--port n] [--no-open]         local web page
  benchmark [--mode m] [--fixtures dir] [--out file]

Shorten
  run [--mode m] [--query q] -- <command>  run it, print the short version, keep the exit code
  compress [--command c] [--mode m]        stdin to stdout
  expand <ref> [--lines a-b] [--grep text] [--head n] [--tail n]

Code
  outline <file>        symbol <file> <name>        refs <name>
  search <query>        map                         context <task>

Settings
  mode [safe|balanced|aggressive|extreme|auto]
  config [get [key] | set key value | path], reset
  cache clear [--project], memory [list | add <kind> <text> | forget <id> | clear]

Used by agents: hook <agent> <event>, statusline, mcp
Most commands take --json. TOKWISP_DISABLE=1 switches TokWisp off for one process.
";

fn main() {
    cmd::core::elapsed_us(); // Starts the clock.
    let args: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect();
    let Ok(args) = args else {
        // Replacing the bytes would run a command on another file than the one that was named.
        eprintln!("tokwisp: arguments must be UTF-8");
        std::process::exit(2);
    };
    std::process::exit(dispatch(&args));
}

fn dispatch(args: &[String]) -> i32 {
    let (name, rest) = match args.split_first() {
        Some((n, r)) => (n.as_str(), r),
        None => ("help", args),
    };
    // Nothing an agent runs may print a panic; `run` falls back to the plain output.
    if matches!(name, "hook" | "statusline" | "run" | "mcp") {
        std::panic::set_hook(Box::new(|_| {}));
    }
    // `tokwisp stats | head -1` ends quietly. Not for commands that change files or talk to other programs.
    #[cfg(unix)]
    if !matches!(
        name,
        "hook"
            | "statusline"
            | "run"
            | "mcp"
            | "__drain"
            | "dashboard"
            | "doctor"
            | "init"
            | "uninstall"
            | "rollback"
            | "enable"
            | "disable"
            | "update"
    ) {
        // SAFETY: restores the default action before any other thread exists.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    }
    let asks_help = rest.first().is_some_and(|a| a == "--help" || a == "-h");
    let result = match name {
        "hook" => return hook::hook(rest),
        "statusline" => {
            return std::panic::catch_unwind(|| statusline::statusline(rest)).unwrap_or(0)
        }
        "run" => return run::run(rest),
        "mcp" => return mcp::mcp(rest),
        "__drain" => return run::drain(),
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            return 0;
        }
        "version" | "--version" | "-V" => {
            println!("tokwisp {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        "init" => return install::init(rest),
        "uninstall" => return install::uninstall(rest),
        "rollback" => return install::rollback(rest),
        "doctor" => return install::doctor(rest),
        "status" => return install::status(rest),
        "enable" | "disable" => {
            let on = if name == "enable" { "on" } else { "off" };
            return install::enable(&[&[on.to_string()], rest].concat());
        }
        "update" => return install::update(rest),
        "dashboard" => return dashboard::dashboard(rest),
        _ if asks_help => {
            let lines: Vec<&str> = HELP
                .lines()
                .filter(|l| {
                    l.split_whitespace()
                        .any(|w| w.trim_end_matches(',') == name)
                })
                .collect();
            if lines.is_empty() {
                Err(format!("no command {name}; see tokwisp help"))
            } else {
                println!("{}", lines.join("\n"));
                Ok(0)
            }
        }
        "compress" => cmd::compress(rest),
        "expand" => cmd::expand(rest),
        "outline" => cmd::outline(rest),
        "symbol" => cmd::symbol(rest),
        "search" => cmd::search(rest),
        "map" => cmd::map(rest),
        "context" => cmd::context(rest),
        "refs" => cmd::refs(rest),
        "stats" => report::stats(rest),
        "report" => report::report(rest),
        "mode" => cmd::mode(rest),
        "config" => cmd::config(rest),
        "reset" => cmd::reset(rest),
        "cache" => cmd::cache(rest),
        "memory" => cmd::memory(rest),
        "benchmark" => bench::benchmark(rest),
        _ => Err(format!(
            "no command {}; see tokwisp help",
            cmd::core::clean(name)
        )),
    };
    result.unwrap_or_else(|e| {
        eprintln!("tokwisp {name}: {e}");
        2
    })
}
