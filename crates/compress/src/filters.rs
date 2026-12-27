//! Filters for tests, installs, builds, tables, traces and logs. Each one only marks lines in the `Doc`.
use crate::detect::Kind;
use crate::doc::{count, head, thousands, Doc, Why};
use crate::signal::{self, is_note, scan, stamp};
use crate::Mode;
use std::collections::HashMap;

fn indent(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

fn all_of(t: &str, set: &str) -> bool {
    t.chars().all(|c| set.contains(c))
}

fn any_start(t: &str, starts: &[&str]) -> bool {
    starts.iter().any(|s| t.starts_with(s))
}

fn number(t: &str) -> bool {
    !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())
}

// ---- tests ----

/// A line that reports success and nothing else.
pub fn passed(t: &str) -> Option<Why> {
    match t.chars().next()? {
        '✓' | '✔' | '√' | '✅' => {
            return if t.contains(" failed)") || t.contains(" failed |") {
                None
            } else if t.contains(" test)") || t.contains(" tests)") || t.contains(" tests |") {
                Some(Why::PassedSuite)
            } else {
                Some(Why::Passed)
            }
        }
        '.' if t.len() >= 5 && all_of(t, ".") => return Some(Why::Progress),
        _ => {}
    }
    let b = t.as_bytes();
    if t.starts_with("test ") && (t.ends_with(" ... ok") || t.contains(" ... ok <"))
        || t.ends_with(") ... ok")
    {
        return Some(Why::Passed);
    }
    if any_start(t, &["--- PASS: ", "PASS ["])
        || (t.contains("::")
            && (t.ends_with(" PASSED") || (t.contains(" PASSED ") && t.ends_with("%]"))))
        || (t.contains(" > ") && t.ends_with(" PASSED"))
    {
        return Some(Why::Passed);
    }
    if let Some(rest) = t.strip_prefix("ok ") {
        let mut w = rest.split_whitespace();
        let id = w.next().unwrap_or("");
        if number(id) {
            return (!rest.contains("# SKIP") && !rest.contains("# TODO")).then_some(Why::Passed);
        }
        return (rest.starts_with([' ', '\t'])
            && w.next()
                .is_some_and(|x| x == "(cached)" || x.ends_with('s')))
        .then_some(Why::PassedSuite);
    }
    if t.starts_with("PASS ") && t.contains(['.', '/']) {
        return Some(Why::PassedSuite);
    }
    // pytest: "tests/test_a.py ..s..   [ 12%]"
    if b.ends_with(b"%]") && t.contains(".py ") {
        let dots = t.split_whitespace().nth(1).unwrap_or("");
        if !dots.is_empty() && all_of(dots, ".sx") {
            return Some(Why::Progress);
        }
    }
    None
}

pub fn is_test_summary(t: &str) -> bool {
    any_start(
        t,
        &[
            "test result: ",
            "=== RUN ",
            "--- FAIL: ",
            "Test Suites: ",
            "Test Files ",
            "# tests ",
            "ℹ tests ",
            "TAP version",
            "Tests run: ",
            "FAILED tests/",
            "not ok ",
        ],
    ) || (t.starts_with("==")
        && (t.contains(" passed") || t.contains(" failed") || t.contains("test session starts")))
        || (t.contains(" passing (") && t.ends_with(')'))
}

const TEST_NOISE: [&str; 26] = [
    "=== RUN ",
    "=== PAUSE ",
    "=== CONT ",
    "=== NAME ",
    "platform ",
    "cachedir: ",
    "rootdir: ",
    "plugins: ",
    "configfile: ",
    "asyncio: ",
    "Ran all test suites",
    "Snapshots:   0 total",
    "# Subtest: ",
    "Running unittests ",
    "Running tests/",
    "Doc-tests ",
    "Start at ",
    "Duration ",
    "TAP version",
    "RUN  v",
    "ℹ cancelled 0",
    "ℹ skipped 0",
    "ℹ todo 0",
    "# cancelled 0",
    "# skipped 0",
    "# todo 0",
];

pub fn tests(doc: &mut Doc) {
    let n = doc.len();
    let mut i = 0;
    let mut empty_run = false;
    while i < n {
        if doc.quiet[i] {
            i += 1;
            continue;
        }
        let line = doc.lines[i];
        let t = line.trim();
        if let Some(why) = passed(t) {
            doc.sure(i, why);
            // TAP: the yaml block of a passed test
            if doc.lines.get(i + 1).is_some_and(|l| l.trim() == "---") {
                let deep = indent(doc.lines[i + 1]);
                let mut j = i + 1;
                while j < n && (indent(doc.lines[j]) >= deep || doc.lines[j].is_empty()) {
                    doc.sure(j, Why::TestNoise);
                    j += 1;
                    if doc.lines[j - 1].trim() == "..." {
                        break;
                    }
                }
                i = j;
                continue;
            }
        } else if let Some(rest) = t.strip_prefix("running ") {
            if rest.ends_with(" test") || rest.ends_with(" tests") {
                empty_run = rest.starts_with("0 ");
                doc.sure(i, Why::TestNoise);
            }
        } else if (empty_run && t.starts_with("test result: ok. 0 passed"))
            || any_start(t, &TEST_NOISE)
            || t == "PASS"
            || (t.starts_with("?") && t.ends_with("[no test files]"))
            || (line.starts_with(' ') && t.starts_with("1..") && number(&t[3..]))
        {
            doc.sure(i, Why::TestNoise);
        } else if t.ends_with("100%")
            && t.split_whitespace().count() >= 4
            && !t.starts_with("TOTAL")
        {
            doc.drop(i, Why::Covered);
        } else if t.contains('|') && !t.starts_with("All files") {
            let mut cells = t
                .split('|')
                .skip(1)
                .map(str::trim)
                .filter(|c| !c.is_empty());
            let full = cells.clone().count() >= 4 && cells.all(|c| c == "100");
            if full {
                doc.drop(i, Why::Covered);
            }
        }
        i += 1;
    }
    library_code(doc);
    // A heading whose tests all passed says nothing any more. Read upwards so that nested groups fall together.
    let mut below: Option<(usize, bool)> = None;
    for i in (0..n).rev() {
        if doc.quiet[i] || doc.lines[i].trim().is_empty() {
            continue;
        }
        let deep = indent(doc.lines[i]);
        match doc.why[i] {
            Why::Passed => below = Some((deep, true)),
            Why::TestNoise => {}
            _ => {
                let heading = below.is_some_and(|(d, gone)| gone && d > deep)
                    && !doc.loud[i]
                    && !doc.lines[i].starts_with("==");
                if heading && doc.kept(i) && !doc.pin[i] {
                    doc.why[i] = Why::TestNoise;
                    below = Some((deep, true));
                } else {
                    below = Some((deep, false));
                }
            }
        }
    }
}

/// pytest prints the source of every function on the way to the error, libraries included. Each block ends with its place.
fn library_code(doc: &mut Doc) {
    let mut from = None;
    for i in 0..doc.len() {
        let line = doc.lines[i];
        if line.starts_with("_ _ _") || line.starts_with("____") {
            from = Some(i + 1);
        } else if signal::starts_place(line) {
            if let (Some(from), true) = (from.take(), is_library(line)) {
                for k in from..i {
                    // Source is indented or marked with ">"; anything else could be a message.
                    if doc.lines[k].starts_with([' ', '>']) {
                        doc.sure(k, Why::LibFrame);
                    } else {
                        doc.drop(k, Why::LibFrame);
                    }
                }
            }
        }
    }
}

// ---- installs, builds, images ----

/// Which tool prints lines like this one. Only shapes that no other text has.
pub fn tool_of(t: &str) -> Option<Kind> {
    if any_start(
        t,
        &[
            "npm warn ",
            "npm WARN ",
            "npm error ",
            "npm ERR! ",
            "Collecting ",
            "Requirement already satisfied: ",
            "Successfully installed ",
            "➤ YN0",
            "Setting up ",
            "Get:1 ",
            "Progress: resolved ",
            "# npm audit report",
            "Resolved ",
            "Installed ",
        ],
    ) && (!t.starts_with("Resolved") && !t.starts_with("Installed") || t.contains(" package"))
        || (t.starts_with("added ") && t.contains(" package"))
    {
        return Some(Kind::Install);
    }
    if t.starts_with('#') && image_step(t).is_some_and(|r| r.starts_with(['[', 'D', 'C']))
        || (t.starts_with("Step ") && t.contains(" : "))
        || layer(t)
    {
        return Some(Kind::Docker);
    }
    if any_start(
        t,
        &[
            "error[E",
            "warning: unused",
            "make: *** ",
            "make[1]: ",
            "> Task :",
            "[INFO] BUILD ",
            "[INFO] ---",
            "error: could not compile",
            "BUILD FAILED",
            "BUILD SUCCESSFUL",
            "Finished `",
        ],
    ) || (t.contains(": error TS"))
        || (t.starts_with("Compiling ") && t.contains(" v"))
        || (t.starts_with("[") && t.contains("%] Building "))
        || (t.contains(": error: ") && signal::starts_place(t))
    {
        return Some(Kind::Build);
    }
    let mut w = t.split_whitespace();
    let (first, second) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
    let place = first
        .split_once(':')
        .is_some_and(|(a, b)| number(a) && number(b));
    if (place && matches!(second, "error" | "warning" | "✖" | "⚠"))
        || (t.starts_with("✖ ") && t.contains(" problem"))
        || (signal::starts_place(t)
            && second.len() >= 4
            && second.as_bytes()[0].is_ascii_uppercase()
            && second.bytes().skip(1).all(|b| b.is_ascii_digit()))
    {
        return Some(Kind::Lint);
    }
    // "main.go:6:14: cannot use …"
    let finding = first.ends_with(':')
        && signal::starts_place(first)
        && first.trim_end_matches(':').rsplit(':').take(2).all(number);
    (finding || t.starts_with("--> ") || t.contains(" - error TS") || t.starts_with("ld: "))
        .then_some(Kind::Build)
}

/// Text after the "#12 " of a BuildKit line.
fn image_step(t: &str) -> Option<&str> {
    let (id, rest) = t.strip_prefix('#')?.split_once(' ')?;
    number(id).then_some(rest)
}

/// "a1b2c3d4e5f6: Pull complete"
fn layer(t: &str) -> bool {
    t.split_once(": ").is_some_and(|(id, rest)| {
        id.len() == 12
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && any_start(
                rest,
                &[
                    "Pull",
                    "Waiting",
                    "Downloading",
                    "Extracting",
                    "Verifying",
                    "Download complete",
                    "Already exists",
                    "Layer already",
                    "Pushed",
                    "Pushing",
                    "Preparing",
                    "Mounted",
                ],
            )
    })
}

const PROGRESS: [&str; 72] = [
    "Compiling ",
    "Checking ",
    "Downloaded ",
    "Downloading ",
    "Fresh ",
    "Dirty ",
    "Locking ",
    "Updating ",
    "Adding ",
    "Blocking waiting",
    "Building [",
    "Fetching ",
    "Using cached ",
    "Requirement already satisfied",
    "Collecting ",
    "Installing build dependencies",
    "Getting requirements to build",
    "Preparing metadata",
    "Installing backend dependencies",
    "Building wheel",
    "Created wheel for ",
    "Stored in directory",
    "Attempting uninstall",
    "Found existing installation",
    "Uninstalling ",
    "Successfully uninstalled",
    "Installing collected packages",
    "Obtaining dependency",
    "Progress: ",
    "[1/4] ",
    "[2/4] ",
    "[3/4] ",
    "[4/4] ",
    "Get:",
    "Hit:",
    "Ign:",
    "Selecting previously unselected",
    "Preparing to unpack ",
    "Unpacking ",
    "Setting up ",
    "Processing triggers ",
    "(Reading database",
    "Reading package lists",
    "Building dependency tree",
    "Reading state information",
    "==> Fetching ",
    "==> Downloading ",
    "==> Pouring ",
    "go: downloading ",
    "go: finding ",
    "go: extracting ",
    "-- Detecting ",
    "-- Check for working ",
    "-- Looking for ",
    "-- Performing Test ",
    "Downloading from ",
    "Downloaded from ",
    "Download https://",
    "Downloading https://",
    "---> ",
    "Removing intermediate container",
    "Sending build context",
    "Built target ",
    "Consolidate compiler",
    "Scanning dependencies",
    "Resolving dependencies",
    "Using ",
    "Built ",
    "Bundling ",
    "Copying ",
    "Prepared ",
    "Resolving ",
];

const NOISE: [&str; 22] = [
    "npm http ",
    "npm timing ",
    "npm verbose ",
    "npm silly ",
    "npm sill ",
    "npm info ",
    "run `npm fund`",
    "npm notice New ",
    "npm notice Changelog",
    "npm notice To update",
    "npm notice Run ",
    "= note: `#[warn(",
    "= note: `#[deny(",
    "= help: for further information visit",
    "Nothing to compile",
    "Using 'UTF-8'",
    "skip non existing",
    "Total time",
    "Finished at",
    "Using auto detected",
    "% Total ",
    "Dload  Upload",
];

const IMAGE: [&str; 20] = [
    "sha256:",
    "transferring",
    "extracting",
    "resolve ",
    "exporting",
    "writing image",
    "DONE",
    "CACHED",
    "[internal]",
    "reading",
    "pushing",
    "preparing",
    "unpacking",
    "sending",
    "importing",
    "inferred",
    "...",
    "[auth]",
    "load ",
    "resolving",
];

fn progress(t: &str) -> Option<Why> {
    let bar = |c: char| matches!(c, '━' | '█' | '▓' | '░' | '╸');
    if any_start(t, &PROGRESS)
        || layer(t)
        || t.contains("--:--:--")
        || (t.len() > 5 && all_of(t, "+#"))
        || (t.chars().filter(|c| bar(*c)).count() >= 5)
    {
        return Some(Why::Progress);
    }
    if any_start(t, &NOISE) || t == "npm notice" || t.ends_with("looking for funding") {
        return Some(Why::Noise);
    }
    if any_start(
        t,
        &[
            "npm warn deprecated",
            "npm WARN deprecated",
            "WARN  deprecated",
        ],
    ) {
        return Some(Why::Deprecated);
    }
    let b = t.as_bytes();
    match b.first()? {
        // "[ 12%] Building", "[12/340] Linking"
        b'[' => {
            let (inside, rest) = t[1..].split_once(']')?;
            let step = inside.trim().trim_end_matches('%');
            let step = number(step)
                || step
                    .split_once('/')
                    .is_some_and(|(a, z)| number(a) && number(z));
            if step && rest.starts_with(' ') && !rest.starts_with(" RUN") {
                return Some(Why::Progress);
            }
            let info = t.strip_prefix("[INFO]")?.trim();
            (info.is_empty()
                || all_of(info, "-")
                || info.starts_with("--- ")
                || any_start(info, &PROGRESS)
                || any_start(info, &NOISE))
            .then_some(Why::Noise)
        }
        b'>' => (t.starts_with("> Task :") && !t.ends_with("FAILED")).then_some(Why::Progress),
        b'm' => (t.starts_with("make[") && t.contains("ing directory")).then_some(Why::Noise),
        b'#' => {
            let rest = image_step(t)?;
            if any_start(rest, &IMAGE) {
                return Some(Why::Progress);
            }
            let (secs, inner) = rest.split_once(' ').unwrap_or((rest, ""));
            secs.parse::<f32>().ok()?;
            if inner.trim().is_empty() {
                return Some(Why::Noise);
            }
            progress(inner.trim())
        }
        b'C' | b'L' | b'A' | b'G' | b'H' => {
            let mut w = t.split_whitespace();
            let tool = matches!(
                w.next(),
                Some("CC" | "CXX" | "LD" | "AR" | "AS" | "GEN" | "HOSTCC" | "HOSTLD" | "CCLD")
            );
            (tool && w.next().is_some() && w.next().is_none()).then_some(Why::Progress)
        }
        _ => {
            if t.starts_with("➤ YN0013") || (t.starts_with("➤ YN0000") && t.contains(['┌', '└']))
            {
                return Some(Why::Progress);
            }
            None
        }
    }
}

fn is_compile(t: &str) -> bool {
    let first = t
        .split(' ')
        .next()
        .unwrap_or("")
        .trim_start_matches("Running `");
    let name = first.rsplit('/').next().unwrap_or(first);
    matches!(
        name,
        "cc" | "gcc"
            | "g++"
            | "c++"
            | "clang"
            | "clang++"
            | "ar"
            | "ranlib"
            | "ld"
            | "libtool"
            | "rustc"
            | "javac"
            | "CARGO="
    ) && (t.contains(" -c ")
        || t.contains(" -o ")
        || t.contains(" rcs ")
        || t.starts_with("Running `"))
}

/// "├─ a@1", "+ a==1.0", "- Installing a (1.0)": one package per line.
fn is_package(t: &str) -> bool {
    if let Some(r) = t.strip_prefix("├─ ").or_else(|| t.strip_prefix("└─ ")) {
        return r.contains('@') && !r.contains(' ');
    }
    if let Some(r) = t.strip_prefix("+ ") {
        return r.contains("==") && !r.contains(' ');
    }
    any_start(
        t,
        &[
            "- Installing ",
            "- Downloading ",
            "- Locking ",
            "Installing ",
        ],
    ) && t.split_whitespace().count() <= 5
}

pub fn build(doc: &mut Doc, mode: Mode, failing: bool) {
    let mut last_command = None;
    let mut packages = vec![];
    // Severity of the rustc-style block we are in, and how many of each there are.
    let mut block = ' ';
    let mut excerpts = vec![];
    let (mut warnings, mut errors) = (0, 0);
    for i in 0..doc.len() {
        if doc.quiet[i] {
            continue;
        }
        let line = doc.lines[i];
        let t = line.trim();
        if t.is_empty() {
            block = ' ';
            continue;
        }
        if is_compile(t) {
            doc.drop(i, Why::Command);
            last_command = Some(i);
            continue;
        }
        if doc.loud[i] {
            // The command that failed is part of the error.
            if let (Some(c), true) = (last_command.take(), failing) {
                doc.why[c] = Why::Keep;
            }
        }
        if let Some(why) = progress(t) {
            // "Compiling failure v0.1.8": a crate name, not a failure. A failed configure probe is normal too.
            let crate_line = why == Why::Progress
                && t.split_whitespace().nth(2).is_some_and(|v| {
                    v.starts_with('v') && v[1..].starts_with(|c: char| c.is_ascii_digit())
                });
            if crate_line || (!failing && t.starts_with("-- ")) {
                doc.sure(i, why);
            } else {
                doc.drop(i, why);
            }
        } else if is_package(t) {
            packages.push(i);
        } else if line.starts_with("warning") {
            block = 'w';
            warnings += 1;
        } else if line.starts_with("error") {
            block = 'e';
            errors += 1;
        } else if block != ' ' && !doc.loud[i] {
            let gutter = t
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start();
            if gutter.starts_with('|') || t == "..." {
                excerpts.push((i, block));
            }
        }
    }
    doc.limit(
        &packages,
        if mode == Mode::Balanced { 10 } else { 3 },
        Why::Package,
    );
    for (i, block) in excerpts {
        let cut = match (block, mode) {
            ('w', Mode::Balanced) => warnings > 10,
            ('w', _) => true,
            (_, Mode::Extreme) => errors > 3,
            _ => errors > 40,
        };
        if cut {
            doc.drop(i, Why::CodeFrame);
        }
    }
}

// ---- tables ----

/// Column start of STATUS/STATE/READY if the line is a header like "NAME   READY   STATUS".
pub fn header(line: &str) -> Option<Option<usize>> {
    let cols: Vec<&str> = line
        .split("  ")
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    let ok = cols.len() >= 3
        && cols.iter().all(|c| {
            c.chars().any(|x| x.is_ascii_uppercase())
                && c.chars().all(|x| {
                    x.is_ascii_uppercase() || matches!(x, ' ' | '-' | '(' | ')' | '%' | '/' | '_')
                })
        });
    ok.then(|| {
        ["STATUS", "STATE", "PHASE"]
            .iter()
            .find_map(|s| line.find(s))
    })
}

pub fn table(doc: &mut Doc, mode: Mode) {
    let Some(h) = (0..doc.len().min(20)).find(|&i| header(doc.lines[i]).is_some()) else {
        return;
    };
    let col = header(doc.lines[h]).flatten();
    let rows: Vec<usize> = (h + 1..doc.len())
        .filter(|&i| doc.kept(i) && !doc.quiet[i] && !doc.lines[i].is_empty())
        .collect();
    // "0/1 Running" and "Running" with 187 restarts are not fine, and differ from the rest only in numbers.
    let restarts = doc.lines[h].find("RESTARTS");
    for &i in &rows {
        let line = doc.lines[i];
        let restarted = restarts
            .and_then(|c| line.get(c..)?.split_whitespace().next())
            .is_some_and(|n| number(n) && n != "0");
        let not_ready = line.split_whitespace().any(|w| {
            w.split_once('/')
                .is_some_and(|(a, b)| number(a) && number(b) && a != b)
        }) && !line.contains(" Completed ");
        doc.pin[i] |= restarted || not_ready;
    }
    let keep = match mode {
        Mode::Balanced => 40,
        Mode::Aggressive => 15,
        _ => 6,
    };
    if rows.len() <= keep {
        return;
    }
    let state = |l: &str| -> Option<String> {
        let cell = l.get(col?..)?;
        Some(cell.split_whitespace().next().unwrap_or("").to_string())
    };
    let mut seen: HashMap<String, usize> = HashMap::new();
    for &i in &rows {
        if let Some(s) = state(doc.lines[i]) {
            *seen.entry(s).or_default() += 1;
        }
    }
    let common = seen
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|m| m.0);
    let mut gone = vec![];
    for (n, &i) in rows.iter().enumerate() {
        if n < keep || doc.loud[i] || doc.pin[i] || state(doc.lines[i]) != common {
            continue;
        }
        doc.drop(i, Why::Row);
        gone.push(i);
    }
    if let Some(&first) = gone.first() {
        let what = common.map_or(String::new(), |c| format!(", all {c}"));
        doc.note.insert(
            first,
            format!("… {} left out{what}", count(gone.len(), "more row")),
        );
    }
}

// ---- stack traces ----

pub fn is_frame(t: &str) -> bool {
    (t.starts_with("at ") && (t.contains('(') || has_line_number(t))) || (t.starts_with("File \"") && t.contains("\", line ")) || (t.starts_with("from ") && t.contains(":in "))
        // node: "TestContext.<anonymous> (/app/x.test.js:15:31)", but not "Unexpected token (a.js:1:2)"
        || (t.ends_with(')')
            && t.split_once(" (").is_some_and(|(f, _)| {
                !f.trim_start_matches("async ").trim_start_matches("new ").contains(' ')
            })
            && t.trim_end_matches(')').rsplit(':').take(2).filter(|n| number(n)).count() == 2)
}

fn has_line_number(t: &str) -> bool {
    t.rsplit_once(':')
        .is_some_and(|(_, n)| number(n.trim_end_matches(')')))
}

fn is_library(t: &str) -> bool {
    const PLACES: [&str; 20] = [
        "node_modules",
        "node:",
        "site-packages",
        "dist-packages",
        "/lib/python3",
        "/rustc/",
        "/.cargo/registry",
        "/go/src/",
        "/pkg/mod/",
        "/usr/lib/",
        "<frozen ",
        "<anonymous>",
        "(internal/",
        "/gems/",
        "java.base/",
        "(Unknown Source)",
        "(Native Method)",
        "/library/std/",
        "/library/core/",
        "webpack-internal",
    ];
    const PACKAGES: [&str; 22] = [
        "java.",
        "javax.",
        "jakarta.",
        "sun.",
        "jdk.",
        "com.sun.",
        "org.springframework.",
        "org.junit.",
        "org.apache.",
        "org.hibernate.",
        "org.gradle.",
        "org.eclipse.",
        "io.netty.",
        "kotlin.",
        "kotlinx.",
        "scala.",
        "System.",
        "Microsoft.",
        "Xunit.",
        "std::",
        "core::",
        "alloc::",
    ];
    let name = t.strip_prefix("at ").unwrap_or(t);
    PLACES.iter().any(|p| t.contains(p)) || any_start(name, &PACKAGES)
}

/// Number of lines of the frame that starts at `i` (0: no frame) and whether it is library code.
fn frame(doc: &Doc, i: usize, rust: bool) -> (usize, bool) {
    let line = doc.lines[i];
    let t = line.trim_start();
    let next = doc.lines.get(i + 1).copied().unwrap_or("");
    if is_frame(t) {
        let mut n = 1;
        if t.starts_with("File \"") {
            while n < 16
                && doc.lines.get(i + n).is_some_and(|l| {
                    !l.trim().is_empty() && indent(l) > indent(line) && !is_frame(l.trim_start())
                })
            {
                n += 1;
            }
        }
        return (n, is_library(t));
    }
    // pytest: "billing/invoice.py:33: in load" and its source line
    if t.contains(": in ") && signal::starts_place(line) {
        let n = (1..8)
            .take_while(|k| doc.lines.get(i + k).is_some_and(|l| l.starts_with("    ")))
            .count();
        return (1 + n, is_library(t));
    }
    if rust && t.split_once(": ").is_some_and(|(n, _)| number(n)) {
        let name = t.split_once(": ").map_or("", |x| x.1);
        let two = next.trim_start().starts_with("at ");
        let lib = any_start(
            name.trim_start_matches('<'),
            &[
                "std::", "core::", "alloc::", "tokio::", "rust_", "__rust", "_",
            ],
        ) || (two && is_library(next.trim_start()))
            || name.starts_with("test::");
        return (1 + usize::from(two), lib);
    }
    // Go: "main.run(0x1)" or "created by main.run", then a tab and its file. A compiler error has a place of its own.
    if (line.ends_with(')') || line.starts_with("created by "))
        && !line.starts_with([' ', '\t'])
        && !line.contains(".go:")
        && next.starts_with('\t')
        && next.contains(".go:")
    {
        return (
            2,
            is_library(next) || line.starts_with("runtime.") || line.starts_with("testing."),
        );
    }
    (0, false)
}

pub fn traces(doc: &mut Doc, mode: Mode) {
    let own_max = match mode {
        Mode::Balanced => 12,
        Mode::Aggressive => 6,
        _ => 3,
    };
    let mut rust = false;
    let mut i = 0;
    while i < doc.len() {
        rust = (rust || doc.lines[i].trim_start().starts_with("stack backtrace:"))
            && !doc.lines[i].is_empty();
        let mut run = vec![];
        let mut j = i;
        while j < doc.len() && !doc.quiet[j] {
            let (n, lib) = frame(doc, j, rust);
            if n == 0 {
                break;
            }
            run.push((j, n, lib));
            j += n;
        }
        if run.len() < 3 {
            i = i.max(j.max(i + 1));
            continue;
        }
        // Python prints the innermost frame last.
        let python =
            doc.lines[i].trim_start().starts_with("File \"") || doc.lines[i].contains(": in ");
        if python {
            run.reverse();
        }
        let own = run.iter().filter(|f| !f.2).count();
        let mut seen = 0;
        for (n, &(at, size, lib)) in run.iter().enumerate() {
            seen += usize::from(!lib);
            let stay = if own == 0 {
                n < 3
            } else if lib {
                n == 0
            } else {
                seen <= own_max
            };
            if !stay {
                for l in at..at + size {
                    doc.sure(l, if lib { Why::LibFrame } else { Why::OwnFrame });
                }
            }
        }
        i = j;
    }
}

// ---- repeats ----

/// Lines that differ only in numbers, times and ids: the first one stays with a count.
/// A diagnostic is only folded into the same diagnostic (another timestamp is still the same).
pub fn templates(doc: &mut Doc, mode: Mode, log: bool) {
    let mut groups: HashMap<(bool, u64), (usize, usize, usize, usize)> = HashMap::new();
    let mut keys = vec![None; doc.len()];
    for i in 0..doc.len() {
        let line = doc.lines[i];
        if !doc.kept(i)
            || doc.pin[i]
            || doc.quiet[i]
            || doc.edit.contains_key(&i)
            || is_note(line)
            || line.trim().len() < 8
            || is_frame(line.trim_start())
        {
            continue;
        }
        let loud = doc.loud[i];
        let at = stamp(line);
        if loud && at == 0 {
            continue;
        }
        if log && !loud && mode != Mode::Balanced && is_debug(&line[at..]) {
            doc.why[i] = Why::Debug;
            continue;
        }
        let key = (
            loud,
            if loud {
                signal::hash(&line[at..])
            } else {
                signal::template(line)
            },
        );
        keys[i] = Some(key);
        let g = groups.entry(key).or_insert((i, i, 0, 0));
        g.1 = i;
        g.2 += 1;
        g.3 += line.len() + 1;
    }
    let min = if log { 3 } else { 5 };
    for (i, key) in keys.iter().enumerate() {
        let Some(key) = key else { continue };
        let (first, last, n, bytes) = groups[key];
        if n < min && !(key.0 && n > 1) || bytes < doc.lines[first].len() + 60 {
            continue;
        }
        if i != first {
            // Hash equality is enough for shapes, not for diagnostics.
            if !key.0
                || doc.lines[i][stamp(doc.lines[i])..]
                    == doc.lines[first][stamp(doc.lines[first])..]
            {
                doc.why[i] = Why::Similar;
            }
        } else {
            let end = doc.lines[last];
            let when = end[..stamp(end)].trim_matches(['[', ']']);
            let when = if when.is_empty() {
                String::new()
            } else {
                format!(", last {when}")
            };
            doc.suffix.insert(
                i,
                format!(
                    " (×{}{}{when})",
                    thousands(n),
                    if key.0 { "" } else { " similar" }
                ),
            );
        }
    }
}

fn is_debug(rest: &str) -> bool {
    rest.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(4)
        .any(|w| matches!(w, "DEBUG" | "TRACE" | "debug" | "trace"))
}

/// Exact repeats: the same line or group of lines again and again, and paragraphs seen before.
pub fn repeats(doc: &mut Doc) {
    const PERIOD: usize = 64;
    let idx: Vec<usize> = (0..doc.len())
        .filter(|&i| {
            doc.kept(i)
                && !doc.quiet[i]
                && !is_note(doc.lines[i])
                && !doc.suffix.contains_key(&i)
                && !doc.edit.contains_key(&i)
        })
        .collect();
    let hashes: Vec<u64> = idx.iter().map(|&i| signal::hash(doc.lines[i])).collect();
    let same = |doc: &Doc, a: usize, b: usize| {
        hashes[a] == hashes[b] && doc.lines[idx[a]] == doc.lines[idx[b]] && idx[a] - idx[b] == a - b
    };
    let mut last: HashMap<u64, usize> = HashMap::new();
    let mut k = 0;
    while k < idx.len() {
        if let Some(&p) = last.get(&hashes[k]) {
            let period = k - p;
            if period <= PERIOD {
                let mut end = k;
                while end < idx.len() && same(doc, end, end - period) {
                    end += 1;
                }
                let times = (end - k) / period;
                let stop = k + times * period;
                let bytes: usize = idx[k..stop].iter().map(|&i| doc.lines[i].len() + 1).sum();
                if times > 0 && bytes > if period == 1 { 12 } else { 55 } {
                    let why = if period == 1 {
                        Why::RepeatLine
                    } else {
                        Why::RepeatBlock
                    };
                    idx[k..stop].iter().for_each(|&i| doc.why[i] = why);
                    if period == 1 {
                        doc.suffix
                            .insert(idx[p], format!(" (×{})", thousands(times + 1)));
                    } else {
                        doc.note.insert(
                            idx[k],
                            format!(
                                "… the {period} lines above repeat {}",
                                count(times, "more time")
                            ),
                        );
                    }
                    k = stop;
                    continue;
                }
            }
        }
        last.insert(hashes[k], k);
        k += 1;
    }

    let mut seen: HashMap<u64, (usize, usize)> = HashMap::new();
    let mut i = 0;
    while i < doc.len() {
        let start = i;
        let mut bytes = 0;
        let mut h = 0u64;
        while i < doc.len() && !doc.lines[i].is_empty() {
            bytes += doc.lines[i].len() + 1;
            h = h.rotate_left(9) ^ signal::hash(doc.lines[i]);
            i += 1;
        }
        let n = i - start;
        i += 1;
        if n < 2 || bytes < 160 || doc.quiet[start..start + n].contains(&true) {
            continue;
        }
        let (first, len) = *seen.entry(h).or_insert((start, n));
        if first == start
            || len != n
            || doc.lines[first..first + n] != doc.lines[start..start + n]
            || !(start..start + n).any(|l| doc.kept(l))
        {
            continue;
        }
        for l in start..start + n {
            if matches!(
                doc.why[l],
                Why::Keep | Why::LibFrame | Why::OwnFrame | Why::CodeFrame
            ) {
                doc.why[l] = Why::RepeatBlock;
            }
            doc.suffix.remove(&l);
            doc.note.remove(&l);
        }
        doc.note.insert(
            start,
            format!(
                "… {n} lines, same as above: {}",
                head(doc.lines[start].trim(), 60)
            ),
        );
    }
}

// ---- size limits ----

/// The last resort for long output: both ends, every diagnostic and what stands around it.
pub fn window(doc: &mut Doc, mode: Mode, failing: bool) {
    let (mut first, mut last, around) = match mode {
        Mode::Balanced => (500, 500, 5),
        Mode::Aggressive => (60, 60, 3),
        _ => (15, 20, 1),
    };
    let after = if failing { around * 3 } else { around };
    if failing {
        first *= 2;
        last *= 2;
    }
    // Diffs and grouped search results have limits of their own.
    let idx: Vec<usize> = (0..doc.len())
        .filter(|&i| {
            doc.kept(i)
                && !doc.quiet[i]
                && doc.edit.get(&i).is_none_or(|e| e.1 == "git-log")
                && !doc.lines[i].is_empty()
        })
        .collect();
    if idx.len() <= first + last + 10 {
        return;
    }
    let mut stay = vec![false; idx.len()];
    stay[..first].fill(true);
    stay[idx.len() - last..].fill(true);
    let mut budget = 40 * (around + after);
    for k in 0..idx.len() {
        if doc.loud[idx[k]] || doc.pin[idx[k]] {
            let (a, z) = (k.saturating_sub(around), (k + after + 1).min(idx.len()));
            // With thousands of diagnostics the lines between them cannot all stay.
            if budget >= z - a {
                budget -= stay[a..z].iter().filter(|s| !**s).count();
                stay[a..z].fill(true);
            }
        }
    }
    for (k, &i) in idx.iter().enumerate() {
        if !stay[k] {
            doc.drop(i, Why::Body);
        }
    }
}

/// Source files: whole in balanced, both ends plus declarations in aggressive, declarations in extreme.
pub fn source(doc: &mut Doc, mode: Mode) {
    let ends = match mode {
        Mode::Aggressive => 150,
        Mode::Extreme => 15,
        _ => return,
    };
    if doc.len() <= ends * 2 + 20 {
        return;
    }
    for i in ends..doc.len() - ends {
        if !is_declaration(doc.lines[i]) {
            doc.drop(i, Why::Body);
        }
    }
}

pub fn is_declaration(line: &str) -> bool {
    const MODIFIERS: [&str; 13] = [
        "pub",
        "pub(crate)",
        "export",
        "default",
        "async",
        "static",
        "public",
        "private",
        "protected",
        "final",
        "abstract",
        "unsafe",
        "override",
    ];
    const WORDS: [&str; 17] = [
        "fn",
        "def",
        "class",
        "struct",
        "enum",
        "trait",
        "impl",
        "interface",
        "type",
        "func",
        "function",
        "module",
        "namespace",
        "macro_rules!",
        "#",
        "##",
        "###",
    ];
    let t = line.trim_start_matches(['+', '-']);
    if indent(t) > 8 {
        return false;
    }
    let mut w = t
        .split_whitespace()
        .skip_while(|w| MODIFIERS.contains(w))
        .map(|w| w.split(['<', '(']).next().unwrap_or(w));
    w.next().is_some_and(|w| WORDS.contains(&w))
}

pub fn long_lines(doc: &mut Doc, mode: Mode, query: Option<&str>, diff: bool) {
    let max = match mode {
        Mode::Balanced if diff => return,
        Mode::Balanced => 2000,
        Mode::Aggressive => 600,
        _ => 300,
    };
    let terms = query.map(signal::terms).unwrap_or_default();
    for i in 0..doc.len() {
        // Joined names are already wrapped to a readable width.
        if !doc.kept(i) || doc.edit.get(&i).is_some_and(|e| e.1 == "listing") {
            continue;
        }
        let line: &str = doc.edit.get(&i).map_or(doc.lines[i], |e| &e.0);
        // Diagnostics and changed lines get far more room, but not megabytes.
        let max = if doc.loud[i] || doc.pin[i] || doc.quiet[i] {
            max.max(4000)
        } else {
            max
        };
        if line.len() <= max + 60 {
            continue;
        }
        let a = line.floor_char_boundary(max * 3 / 5);
        let z = line.ceil_char_boundary(line.len() - max * 2 / 5);
        let mut mid = String::new();
        let mut from = a;
        let mut spots: Vec<usize> = terms
            .iter()
            .filter_map(|t| signal::contains_ci(&line[a..z], t))
            .collect();
        if doc.loud[i] {
            // the first word that made it a diagnostic
            let step = 200;
            let mut p = a;
            while p < z && spots.len() < 14 {
                let q = line.ceil_char_boundary((p + step).min(z));
                if scan(&line[p..q]).0 {
                    spots.push(p - a);
                }
                p = q;
            }
        }
        spots.sort();
        for s in spots {
            let (b, e) = (
                line.floor_char_boundary((a + s).saturating_sub(80))
                    .max(from),
                line.ceil_char_boundary((a + s + 240).min(z)),
            );
            if e > b {
                if b > from {
                    mid += &format!("…[{} chars]…", thousands(b - from));
                }
                mid += &line[b..e];
                from = e;
            }
        }
        if z > from {
            mid += &format!("…[{} chars]…", thousands(z - from));
        }
        let new = format!("{}{mid}{}", &line[..a], &line[z..]);
        if new.len() < line.len() {
            doc.edit.insert(i, (new, "long-lines"));
            doc.cut = true;
        }
    }
}
