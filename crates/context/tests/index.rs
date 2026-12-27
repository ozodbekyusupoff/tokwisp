use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use tokwisp_context::*;
use tokwisp_tokens::estimate;

struct Project {
    dir: TempDir,
    home: TempDir,
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let p = Project {
            dir: TempDir::new().unwrap(),
            home: TempDir::new().unwrap(),
        };
        for (path, text) in files {
            p.write(path, text);
        }
        p
    }
    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let full = self.dir.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }
    fn db(&self) -> PathBuf {
        self.home.path().join("deep/index.db")
    }
    fn open(&self) -> Index {
        Index::open(self.dir.path(), &self.db()).unwrap()
    }
}

fn shop() -> Project {
    Project::new(&[
        ("src/config.ts", "export interface Config { url: string }\n\n/** Reads settings. */\nexport function loadConfig(path: string): Config {\n  return JSON.parse(path);\n}\n"),
        ("src/db/client.ts", "import { Config, loadConfig } from '../config';\n\nexport class DbClient {\n  constructor(config: Config) {}\n  // loadConfig is not used here\n  connect(retries: number) {\n    const c = loadConfig('x');\n    throw new Error('connection refused by host');\n  }\n}\n"),
        ("src/cart.ts", "import { DbClient } from './db/client';\n\nexport function addToCart(id: string) {\n  const client = new DbClient(loadConfigs);\n  return client;\n}\nconst loadConfigs = 'loadConfig';\n"),
        ("src/index.ts", "import { addToCart } from './cart.js';\nimport { DbClient } from './db/client';\naddToCart('1');\nnew DbClient(null);\n"),
        ("README.md", "# Shop\n\nCall `loadConfig` first.\n\n## Payments\n\nRefunds take three days.\n"),
        ("package.json", "{ \"name\": \"shop\" }\n"),
    ])
}

fn paths(hits: &[Hit]) -> Vec<(String, usize)> {
    hits.iter()
        .map(|h| (h.path.display().to_string(), h.line))
        .collect()
}

#[test]
fn search_ranks_exact_then_partial_then_text() {
    let p = shop();
    let index = p.open();
    let hits = index.search("loadConfig", 10).unwrap();
    assert_eq!(
        (hits[0].path.as_path(), hits[0].symbol.as_deref()),
        (Path::new("src/config.ts"), Some("loadConfig"))
    );
    assert!(hits[0].text.contains("export function loadConfig"));
    assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
    assert!(hits
        .iter()
        .all(|h| h.end - h.line < 40 && h.text.lines().count() == h.end - h.line + 1));
    let first = |q: &str| {
        index
            .search(q, 5)
            .unwrap()
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("nothing for {q}"))
    };
    // Case, prefix, subwords, owner, plain words and literal text.
    assert_eq!(first("loadconfig").symbol.as_deref(), Some("loadConfig"));
    assert_eq!(first("addTo").symbol.as_deref(), Some("addToCart"));
    assert_eq!(first("cart").symbol.as_deref(), Some("addToCart"));
    assert_eq!(first("DbClient.connect").symbol.as_deref(), Some("connect"));
    assert_eq!(
        first("where do we load the config?").symbol.as_deref(),
        Some("loadConfig")
    );
    let refused = first("connection refused by host");
    assert_eq!(
        (refused.path.as_path(), refused.symbol.as_deref()),
        (Path::new("src/db/client.ts"), Some("connect"))
    );
    assert!(refused.text.contains("connection refused by host"));
    assert_eq!(first("refunds").path, Path::new("README.md"));
    assert_eq!(index.search("loadConfig", 1).unwrap().len(), 1);
    for nothing in [
        "",
        "   ",
        "\"*'); DROP TABLE files;--()",
        "zzzqqq",
        "NOT",
        "\u{0}",
    ] {
        index.search(nothing, 5).unwrap();
        index.context(nothing, 500).unwrap();
        index.references(nothing, 5).unwrap();
        index.definitions(nothing).unwrap();
    }
    assert!(index.search("zzzqqq", 5).unwrap().is_empty());
}

#[test]
fn several_words_find_the_code_that_fits_all_of_them() {
    let p = Project::new(&[
        ("http/client.py", "class Response:\n    def _read_chunked(self):\n        return self.fp.read()\n\n    def close(self):\n        pass\n"),
        ("aaa/reader.py", "def read():\n    pass\n\ndef client():\n    pass\n"),
        ("tests/test_client.py", "def test_http_client_read_chunked():\n    pass\n"),
    ]);
    let index = p.open();
    let top = |q: &str| index.search(q, 1).unwrap().remove(0);
    assert_eq!(
        top("how does the http client read chunked bodies")
            .symbol
            .as_deref(),
        Some("_read_chunked")
    );
    assert_eq!(
        top("test for http client read chunked").path,
        Path::new("tests/test_client.py")
    );
}

#[test]
fn definitions_and_references() {
    let p = shop();
    let index = p.open();
    let defs = index.definitions("loadConfig").unwrap();
    assert_eq!(defs.len(), 1);
    assert_eq!(
        (defs[0].0.as_path(), defs[0].1.start, defs[0].1.end),
        (Path::new("src/config.ts"), 4, 6)
    );
    assert_eq!(index.definitions("DbClient.connect").unwrap().len(), 1);
    assert!(index.definitions("Other.connect").unwrap().is_empty());
    // Not the definition, not `loadConfigs`, not the string, not the comment; prose last.
    let refs = index.references("loadConfig", 10).unwrap();
    let expected = [
        ("src/db/client.ts", 1),
        ("src/db/client.ts", 7),
        ("README.md", 3),
    ];
    assert_eq!(paths(&refs), expected.map(|(p, l)| (p.to_string(), l)));
    assert_eq!(refs[1].symbol.as_deref(), Some("connect"));
    assert_eq!(index.references("loadConfig", 1).unwrap().len(), 1);
}

#[test]
fn destructured_names_are_references() {
    let p = Project::new(&[
        (
            "config.js",
            "function load() {}\nmodule.exports = { load };\n",
        ),
        (
            "main.js",
            "const { load } = require('./config');\nload();\n",
        ),
    ]);
    let refs = paths(&p.open().references("load", 10).unwrap());
    let expected = [("config.js", 2), ("main.js", 1), ("main.js", 2)];
    assert_eq!(refs, expected.map(|(p, l)| (p.to_string(), l)));
}

#[test]
fn unicode_identifiers() {
    let p = Project::new(&[(
        "a.py",
        "def größe(x):\n    return x\n\ndef größer():\n    return größe(1)\n",
    )]);
    let index = p.open();
    assert_eq!(index.search("GRÖSSE", 5).unwrap().len(), 0);
    assert_eq!(
        index.search("größe", 5).unwrap()[0].symbol.as_deref(),
        Some("größe")
    );
    assert_eq!(
        paths(&index.references("größe", 5).unwrap()),
        [("a.py".to_string(), 5)]
    );
}

#[test]
fn refreshes_only_what_changed() {
    let p = shop();
    let s = p.open().stats();
    assert_eq!((s.files, s.updated, s.removed), (6, 6, 0));
    let s = p.open().stats();
    assert_eq!((s.files, s.updated, s.removed), (6, 0, 0));
    // Same content, new timestamp.
    let text = fs::read(p.dir.path().join("src/cart.ts")).unwrap();
    let file = fs::File::create(p.dir.path().join("src/cart.ts")).unwrap();
    std::io::Write::write_all(&mut &file, &text).unwrap();
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(9))
        .unwrap();
    assert_eq!(p.open().stats().updated, 0);
    p.write("src/config.ts", "export function readConfig() {}\n");
    fs::remove_file(p.dir.path().join("src/cart.ts")).unwrap();
    p.write("src/new.ts", "export const fresh = 1;\n");
    let index = p.open();
    let s = index.stats();
    assert_eq!((s.files, s.updated, s.removed), (6, 2, 1));
    assert!(index.definitions("loadConfig").unwrap().is_empty());
    assert!(index.definitions("addToCart").unwrap().is_empty());
    assert!(index
        .search("addToCart", 9)
        .unwrap()
        .iter()
        .all(|h| h.path != Path::new("src/cart.ts")));
    assert_eq!(index.definitions("readConfig").unwrap().len(), 1);
    assert_eq!(index.definitions("fresh").unwrap().len(), 1);
}

#[test]
fn skips_what_does_not_belong_in_an_index() {
    let p = shop();
    p.write(".gitignore", "build/\n");
    p.write(".ignore", "*.gen.ts\n");
    let marker = "const uniqueMarker = 1;\n";
    for path in [
        "build/out.js",
        "a.gen.ts",
        ".env",
        ".env.local",
        "server.pem",
        "id_rsa",
        "credentials.json",
        "node_modules/x/index.js",
        "yarn.lock",
        "package-lock.json",
        "app.min.js",
        ".git/config",
        ".venv/lib.py",
    ] {
        p.write(path, marker);
    }
    p.write(
        "image.ts",
        [marker.as_bytes(), &[0, 159, 146, 150]].concat(),
    );
    p.write("bundle.js", format!("{marker}{}", "var a=1;".repeat(2000)));
    p.write(
        "big.ts",
        format!("{marker}{}", "// filler\n".repeat(200_000)),
    );
    p.write(".github/workflows/ci.yml", "name: uniqueMarker\n");
    p.write(
        "latin1.py",
        [b"# caf\xe9\ndef latin(): pass\n".as_slice()].concat(),
    );
    let index = p.open();
    assert_eq!(
        paths(&index.search("uniqueMarker", 50).unwrap()),
        [(".github/workflows/ci.yml".to_string(), 1)]
    );
    assert_eq!(index.definitions("latin").unwrap().len(), 1);
    // Skipped files are remembered, not read again.
    assert_eq!(p.open().stats().updated, 0);
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let outside = Project::new(&[("secret.ts", "export const outsideThing = 1;\n")]);
    let p = shop();
    let root = p.dir.path();
    symlink(root, root.join("loop")).unwrap();
    symlink(root.join("src"), root.join("src/again")).unwrap();
    symlink(outside.dir.path(), root.join("elsewhere")).unwrap();
    symlink(outside.dir.path().join("secret.ts"), root.join("linked.ts")).unwrap();
    let index = p.open();
    assert_eq!(index.stats().files, 6);
    assert!(index.search("outsideThing", 5).unwrap().is_empty());
    // An indexed file replaced by a link out of the project is not read through it.
    fs::remove_file(root.join("README.md")).unwrap();
    symlink(outside.dir.path().join("secret.ts"), root.join("README.md")).unwrap();
    assert!(index.search("refunds", 5).unwrap().is_empty());
    // The root itself may be a link.
    let alias = outside.home.path().join("alias");
    symlink(root, &alias).unwrap();
    assert_eq!(Index::open(&alias, &outside.db()).unwrap().stats().files, 5);
}

#[test]
fn rebuilds_a_damaged_or_missing_index() {
    let p = shop();
    p.open();
    let db = p.db();
    fs::write(&db, "this is not a database, it is a text file that is long enough to be read as a header of one........").unwrap();
    assert_eq!(p.open().stats().updated, 6);
    fs::remove_file(&db).unwrap();
    assert_eq!(p.open().stats().files, 6);
    // Damage inside the file, behind a valid header.
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{suffix}", db.display()));
    }
    let mut bytes = fs::read(&db).unwrap();
    let len = bytes.len();
    bytes[4096..len].fill(0x5a);
    fs::write(&db, bytes).unwrap();
    let index = p.open();
    assert_eq!(index.stats().files, 6);
    assert_eq!(
        index.search("loadConfig", 3).unwrap()[0].symbol.as_deref(),
        Some("loadConfig")
    );
    // Another layout, as an older version would leave it.
    drop(index);
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch("DROP TABLE symbols; CREATE TABLE symbols(x); PRAGMA user_version = 999;")
        .unwrap();
    drop(c);
    assert_eq!(p.open().definitions("loadConfig").unwrap().len(), 1);
}

#[test]
fn concurrent_opens_agree() {
    let p = shop();
    for i in 0..300 {
        p.write(
            &format!("src/many/f{i}.ts"),
            format!("export function many{i}() {{ return loadConfig({i}); }}\n"),
        );
    }
    for round in 0..3 {
        if round == 2 {
            fs::write(p.db(), "garbage garbage garbage garbage garbage garbage garbage garbage garbage garbage garbage garbage").unwrap();
        }
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    let index = p.open();
                    assert_eq!(index.stats().files, 306);
                    assert_eq!(index.definitions("many7").unwrap().len(), 1);
                });
            }
        });
        p.write(
            "src/many/f1.ts",
            format!("export function many1() {{ return {round}; }}\n"),
        );
    }
    assert_eq!(p.open().stats().files, 306);
}

#[test]
fn map_puts_dependencies_first_and_keeps_the_budget() {
    let p = shop();
    let index = p.open();
    let map = index.map(400).unwrap();
    let at = |s: &str| {
        map.find(s)
            .unwrap_or_else(|| panic!("{s} missing in\n{map}"))
    };
    assert!(at("src/config.ts") < at("src/cart.ts"));
    assert!(at("src/db/client.ts") < at("src/index.ts"));
    assert!(map.contains("4-6 export function loadConfig(path: string): Config"));
    for budget in [0, 1, 10, 25, 40, 60, 100, 200] {
        let map = index.map(budget).unwrap();
        assert!(estimate(&map) <= budget, "{budget}: {map}");
    }
    assert_eq!(index.map(400).unwrap(), p.open().map(400).unwrap());
}

#[test]
fn context_picks_code_and_neighbours_within_the_budget() {
    let p = shop();
    let index = p.open();
    let text = index
        .context("Fix the retry handling in DbClient connect", 600)
        .unwrap();
    assert!(text.starts_with("## src/db/client.ts"), "{text}");
    assert!(text.contains("connection refused by host"), "{text}");
    assert!(
        text.contains("## src/config.ts"),
        "dependency missing: {text}"
    );
    let text = index
        .context("rename something in src/cart.ts", 600)
        .unwrap();
    assert!(text.starts_with("## src/cart.ts"), "{text}");
    for budget in [0, 5, 20, 50, 80, 120, 200, 400, 5000] {
        for task in ["DbClient connect loadConfig", "xyzzy", ""] {
            let text = index.context(task, budget).unwrap();
            assert!(estimate(&text) <= budget, "{budget}: {text}");
        }
    }
    assert!(index
        .context("xyzzy", 400)
        .unwrap()
        .contains("src/config.ts"));
}

#[test]
fn a_name_that_every_file_uses_still_links_them() {
    let p = Project::new(&[
        ("a.go", "package m\n\nfunc Main() { Used() }\n"),
        ("b.go", "package m\n\nfunc Used() {}\n"),
    ]);
    let index = p.open();
    assert_eq!(index.map(500).unwrap().lines().nth(1), Some("b.go"));
    let text = index.context("change Main", 500).unwrap();
    assert!(
        text.starts_with("## a.go") && text.contains("## b.go"),
        "{text}"
    );
    for budget in [usize::MAX, usize::MAX / 2 + 10] {
        assert!(index.map(budget).unwrap().contains("Used"));
        assert!(index
            .context("change Main", budget)
            .unwrap()
            .contains("Used"));
    }
}

#[test]
fn a_popular_dependency_does_not_outrank_the_match() {
    let mut files = vec![("lib/base.py".to_string(), "def base(): pass\n".to_string())];
    for i in 0..8 {
        files.push((
            format!("app/chunk{i}.py"),
            format!("from lib.base import base\ndef read_chunk_{i}():\n    base()\n"),
        ));
    }
    let files: Vec<(&str, &str)> = files.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    let text = Project::new(&files)
        .open()
        .context("read chunk", 2000)
        .unwrap();
    assert!(text.starts_with("## app/chunk"), "{text}");
    assert!(text.contains("## lib/base.py"), "{text}");
}

#[test]
fn context_shows_no_line_twice() {
    let body: String = (0..12)
        .map(|i| format!("alpha_{i} = 1\nx{i} = 2\nbeta_{i} = alpha_{i}\n"))
        .collect();
    let class = format!(
        "class Alpha:\n    def beta(self):\n{}\n",
        "        alpha = beta\n".repeat(60)
    );
    let p = Project::new(&[("a.py", &body), ("b.py", &format!("{body}{class}{body}"))]);
    let index = p.open();
    for budget in (100..3000).step_by(100) {
        let text = index.context("alpha beta", budget).unwrap();
        let mut last = 0;
        for line in text.lines() {
            if line.starts_with("## ") {
                last = 0;
            }
            let Some(range) = line
                .strip_prefix("[lines ")
                .and_then(|l| l.strip_suffix(']'))
            else {
                continue;
            };
            let (start, end) = range.split_once('-').unwrap_or((range, range));
            assert!(start.parse::<usize>().unwrap() > last, "{budget}: {text}");
            last = end.parse().unwrap();
        }
    }
}

#[test]
fn names_qualified_by_module_and_files_known_only_by_path() {
    let p = Project::new(&[
        ("os/exec/exec.go", "package exec\n\ntype Cmd struct{ Path string }\n\nfunc (c *Cmd) Wait() error { return nil }\n"),
        ("aaa/other.go", "package aaa\n\ntype Cmd string\n"),
        ("pay/refunds.py", "def charge():\n    return 1\n"),
        ("Makefile", "all:\n\techo hi\n"),
    ]);
    let index = p.open();
    for name in [
        "exec.Cmd",
        "exec.Cmd.Wait",
        "refunds.charge",
        "pay.refunds.charge",
    ] {
        assert_eq!(index.definitions(name).unwrap().len(), 1, "{name}");
    }
    assert!(index.definitions("other.Wait").unwrap().is_empty());
    let first = |q: &str| index.search(q, 1).unwrap().remove(0).path;
    assert_eq!(first("exec.Cmd"), Path::new("os/exec/exec.go"));
    assert_eq!(first("refunds"), Path::new("pay/refunds.py"));
    assert_eq!(first("Makefile"), Path::new("Makefile"));
    let text = index.context("the refunds are wrong", 400).unwrap();
    assert!(text.starts_with("## pay/refunds.py"), "{text}");
}

#[test]
fn ignore_rules_above_the_repository_do_not_count() {
    let p = Project::new(&[
        (".gitignore", "*\n"),
        ("repo/a.py", "def foo(): pass\n"),
        ("repo/sub/b.py", "def bar(): pass\n"),
        ("repo/sub/skip.py", "def no(): pass\n"),
        ("repo/.gitignore", "skip.py\n"),
    ]);
    let files = |root: &str| {
        let db = p.home.path().join(format!("{}.db", root.replace('/', "-")));
        Index::open(&p.dir.path().join(root), &db)
            .unwrap()
            .stats()
            .files
    };
    assert_eq!(files("repo"), 2);
    fs::create_dir(p.dir.path().join("repo/.git")).unwrap();
    assert_eq!(files("repo"), 2);
    // A folder inside of a repository follows the rules of the repository.
    assert_eq!(files("repo/sub"), 1);
}

#[test]
fn library_imports_are_not_project_files() {
    let cases = [
        (
            "pkg/a.py",
            "import json\n",
            "pkg/json.py",
            "def f(): pass\n",
        ),
        (
            "src/a.ts",
            "import { createRoot } from 'react-dom/client';\n",
            "src/db/client.ts",
            "export const q = 1;\n",
        ),
        ("src/a.rs", "use std::fs;\n", "src/fs.rs", "pub fn q() {}\n"),
    ];
    for (from, text, to, target) in cases {
        let p = Project::new(&[(from, text), (to, target), ("pkg/__init__.py", "")]);
        let map = p.open().map(1000).unwrap();
        // Nothing is linked: files are in path order.
        let at = |s: &str| map.find(s).unwrap();
        assert!(at(from) < at(to), "{map}");
    }
}

#[test]
fn equally_good_packages_resolve_the_same_way_every_time() {
    let log = "package log\nfunc Write() {}\n";
    let p = Project::new(&[
        ("a/log/l.go", log),
        ("b/log/l.go", log),
        ("c/log/l.go", log),
        (
            "c/main.go",
            "package main\nimport \"x.org/z/log\"\nfunc main() { log.Write() }\n",
        ),
    ]);
    for _ in 0..8 {
        // The closest one to the importer.
        assert_eq!(
            p.open().map(500).unwrap().lines().nth(1),
            Some("c/log/l.go")
        );
    }
}

#[test]
fn imports_resolve_in_every_language() {
    // (importer, its text, the file it should make important, its text)
    let cases = [
        (
            "app/main.py",
            "from .core import util\nutil.go()\n",
            "app/core/util.py",
            "def go(): pass\n",
        ),
        (
            "app/main.py",
            "from app.core.util import go\n",
            "app/core/util.py",
            "def go(): pass\n",
        ),
        (
            "src/main.rs",
            "mod parser;\nuse parser::run;\n",
            "src/parser/mod.rs",
            "pub fn run() {}\n",
        ),
        (
            "cmd/main.go",
            "package main\nimport \"x.org/a/pkg/log\"\nfunc main() { log.Write() }\n",
            "pkg/log/log.go",
            "package log\nfunc Write() {}\n",
        ),
        (
            "a/Main.java",
            "import b.Tool;\nclass Main { Tool t; }\n",
            "b/Tool.java",
            "package b;\npublic class Tool {}\n",
        ),
        (
            "a/Main.java",
            "import static b.Tool.run;\nclass Main {}\n",
            "b/Tool.java",
            "package b;\npublic class Tool {}\n",
        ),
        (
            "a/Main.java",
            "import b.c.*;\nclass Main {}\n",
            "src/b/c/Tool.java",
            "package b.c;\npublic class Tool {}\n",
        ),
        (
            "src/main.c",
            "#include \"util.h\"\nint main(void) { return 0; }\n",
            "include/util.h",
            "int util(void);\n",
        ),
        (
            "src/main.php",
            "<?php\nuse App\\Models\\User;\nnew User();\n",
            "lib/Models/User.php",
            "<?php\nclass User {}\n",
        ),
        (
            "src/a.tsx",
            "import { api } from '@/lib/api';\n",
            "src/lib/api.ts",
            "export const api = 1;\n",
        ),
        (
            "src/a.js",
            "const x = require('./lib');\n",
            "src/lib/index.js",
            "module.exports = {};\n",
        ),
    ];
    for (from, text, to, target) in cases {
        let p = Project::new(&[
            (from, text),
            (to, target),
            ("zz/other.py", "x = 1\n"),
            ("aa/other.go", "package aa\n"),
        ]);
        let map = p.open().map(1000).unwrap();
        assert_eq!(map.lines().nth(1), Some(to), "{from}: {map}");
    }
}

#[test]
fn odd_roots() {
    let p = Project::new(&[]);
    let index = p.open();
    assert_eq!(index.stats().files, 0);
    assert!(index.search("x", 5).unwrap().is_empty());
    index.map(100).unwrap();
    index.context("x", 100).unwrap();
    assert!(Index::open(&p.dir.path().join("missing"), &p.db()).is_err());
    // The index may live inside the project without indexing itself.
    p.write("a.py", "x = 1\n");
    let db = p.dir.path().join("index.db");
    Index::open(p.dir.path(), &db).unwrap();
    assert_eq!(Index::open(p.dir.path(), &db).unwrap().stats().updated, 0);
}
