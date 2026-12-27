use std::fs;
use std::path::Path;
use tokwisp_context::*;

fn fixture(name: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

/// The rendered outline without its first line and the `imports:` line, plus the names that are not exported.
fn check(name: &str, lang: Lang, expected: &str, private: &[&str]) {
    let source = fixture(name);
    for source in [source.clone(), source.replace('\n', "\r\n")] {
        let o = outline(Path::new(name), &source);
        assert!(o.parsed, "{name} has syntax errors");
        assert_eq!(o.language, Some(lang));
        assert!(!o.imports.is_empty());
        let text = render_outline(Path::new(name), &o);
        let body: Vec<&str> = text.lines().skip(2).collect();
        assert_eq!(body.join("\n"), expected.trim_matches('\n'), "{name}");
        let hidden: Vec<&str> = o
            .symbols
            .iter()
            .filter(|s| !s.exported)
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(hidden, private, "{name}");
        assert!(o
            .symbols
            .iter()
            .all(|s| !s.signature.contains(['\n', '\r']) && s.start <= s.end && s.end <= o.lines));
    }
}

#[test]
fn typescript() {
    check(
        "store.ts",
        Lang::TypeScript,
        r#"
5 const DEFAULT_TTL = 60_000
8-11 export interface StoreOptions
  10 onEvict(key: string): void
13 export type Entry<T> = { value: T; expires: number }
15 export enum Mode { Fast, Safe }
19-40 export class Store<T> extends EventEmitter
  23-25 constructor(private config: Config)
  31-37 async get(key: string, fallback?: () => Promise<T>): Promise<T | undefined>
  39 private purge = (): void
42 export const createStore = <T,>(config: Config): Store<T>
44-50 export const LIMITS
  46-48 describe(): string
52-54 function helper(a: number, b = 2)"#,
        &["purge"],
    );
}

#[test]
fn javascript() {
    check(
        "app.js",
        Lang::JavaScript,
        r#"
6-9 function start(port)
11 function Server()
Server:
  12-14 Server.prototype.listen = function (port)
16 exports.stop = async (reason)
19 module.exports = { start, Server, restart() { return 1; } }
  19 restart()"#,
        &["listen"],
    );
}

#[test]
fn tsx() {
    check(
        "view.tsx",
        Lang::Tsx,
        r#"
3 type Props = { title: string }
5-8 export default function View({ title }: Props)
10 export const Card = React.memo(({ title }: Props) => <b>{title}</b>)"#,
        &["Props"],
    );
}

#[test]
fn python() {
    check(
        "jobs.py",
        Lang::Python,
        r#"
8 MAX_RETRIES: int = 3
14-38 class Runner(Base, metaclass=Meta)
  19-21 class Settings
    20-21 def load(self)
  25-26 def ready(self) -> bool
  28-36 async def run(self, job: Job, *, retries: int = MAX_RETRIES) -> Result
  38 def _hidden(self)
41-42 def größe(müll: dict[str, int]) -> int"#,
        &["_hidden"],
    );
}

#[test]
fn rust() {
    check(
        "config.rs",
        Lang::Rust,
        r#"
7-12 pub struct Config
14 pub struct Point { pub x: f64, pub y: f64 }
16 pub const DEFAULT_PORT: u16 = 8080
19-22 pub trait Load: Sized
  21 fn load(path: &Path) -> Result<Self, Self::Error>
Config:
  28-31 fn load(path: &Path) -> Result<Self, String>
  35-43 pub async fn connect<'a, T>(&'a self, retries: usize) -> Result<T, String> where T: Default
  44 fn private(&self)
48 macro_rules! config
50 pub enum Level { Low, High }
53-56 mod tests
  55 fn works()"#,
        &["private", "tests", "works"],
    );
}

#[test]
fn go() {
    check(
        "server.go",
        Lang::Go,
        r#"
9 const MaxConns = 100
12 const StateIdle = iota
17 type Handler func(ctx context.Context) error
18 type ID string
22-27 type Server[T any] struct
29-31 type Store interface
  30 Get(key string) (string, error)
34-39 func (s *Server[T]) Handle(ctx context.Context, id ID) error
41 func New[T any](addr string) *Server[T]
43 func helper()"#,
        &["helper"],
    );
}

#[test]
fn java() {
    check(
        "UserService.java",
        Lang::Java,
        r#"
8-32 public class UserService implements Closeable
  9 public static final int MAX = 10
  13 public UserService(Repo repo)
  18-23 public User find(String id, boolean deep) throws NotFound
  25 void audit()
  27-29 static class Cache<K, V>
    28 V get(K key)
  31 enum Role { ADMIN, USER; boolean admin() { return this == ADMIN; } }
    31 boolean admin()
34 interface Repo
  34 User get(String id)
36 record Point(int x, int y)"#,
        &["audit", "Cache", "get", "Role", "admin", "Repo", "Point"],
    );
}

#[test]
fn c() {
    check(
        "buffer.c",
        Lang::C,
        r#"
4 #define BUFFER_MAX 4096
5 #define MIN(a, b) ((a) < (b) ? (a) : (b))
7-13 typedef struct {…} buffer
15 typedef enum { RED, GREEN } color
16 typedef int (*callback)(int)
18 struct node { struct node *next; }
20 const int version = 3
23 int buffer_push(buffer *b, char c)
26-31 int buffer_push(buffer *b, char c)
33 static char **split(const char *s)"#,
        &["split"],
    );
}

#[test]
fn cpp() {
    check(
        "shape.hpp",
        Lang::Cpp,
        r#"
4-31 namespace geo
  7-23 template <typename T> class Shape : public Base
    10 explicit Shape(T size)
    11 virtual ~Shape() = default
    12 virtual double area() const = 0
    13 Shape& operator=(const Shape& other)
    15-18 class Iterator
      17 bool next()
    21 void reset()
  25 using Shapes = std::vector<int>
  27 enum class Kind { Round, Flat }
  29 inline double total(const Shapes& all)
geo.Shape:
  33 void geo::Shape<int>::reset()"#,
        &["reset"],
    );
}

#[test]
fn php() {
    check(
        "Mailer.php",
        Lang::Php,
        r#"
7 const VERSION = '1'
13-29 final class Mailer implements Sender
  15 public const LIMIT = 5
  18 public function __construct(private Transport $transport)
  21-26 public function send(User $to, string $body = ''): bool
  28 private function log(): void
31 interface Sender
  31 public function send(User $to): bool
32 trait Queues
  32 function later()
33 enum Status: string { case Sent = 'sent'; }
34 function helper(int $n): int"#,
        &["log"],
    );
}

#[test]
fn headers_with_cpp_content() {
    let o = outline(
        Path::new("a.h"),
        "namespace n {\nclass A {\npublic:\n  void f();\n};\n}\n",
    );
    assert_eq!(o.language, Some(Lang::Cpp));
    assert_eq!(
        o.symbols
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["n", "A", "f"]
    );
    let o = outline(Path::new("b.h"), "int f(void);\n");
    assert_eq!(
        (o.language, o.symbols[0].name.as_str()),
        (Some(Lang::C), "f")
    );
}

/// Ranges and first lines of what `extract` returns.
fn extracted(file: &str, symbol: &str) -> Vec<(usize, usize, String)> {
    let source = fixture(file);
    extract(Path::new(file), &source, symbol)
        .into_iter()
        .map(|(s, text)| {
            assert_eq!(text.lines().count(), s.end - s.start + 1);
            (
                s.start,
                s.end,
                text.lines().next().unwrap().trim().to_string(),
            )
        })
        .collect()
}

#[test]
fn extract_includes_docs_and_decorators() {
    let one = |file: &str, symbol: &str, start: usize, end: usize, first: &str| {
        assert_eq!(
            extracted(file, symbol),
            [(start, end, first.to_string())],
            "{file} {symbol}"
        );
    };
    one(
        "store.ts",
        "Store",
        17,
        40,
        "// Keeps values until they expire.",
    );
    one("store.ts", "Store.get", 27, 37, "/**");
    one(
        "store.ts",
        "Store.get.isFresh",
        35,
        35,
        "const isFresh = (e: Entry<T>) => e.expires > Date.now();",
    );
    one("store.ts", "LIMITS", 44, 50, "export const LIMITS = {");
    one("app.js", "hidden", 18, 18, "const hidden = 1;");
    one(
        "app.js",
        "Server#listen",
        12,
        14,
        "Server.prototype.listen = function (port) {",
    );
    one(
        "view.tsx",
        "onClick",
        6,
        6,
        "const onClick = React.useCallback(() => {}, []);",
    );
    one("jobs.py", "Runner", 12, 38, "# Runs jobs.");
    one("jobs.py", "Runner.ready", 23, 26, "@property");
    one("jobs.py", "Settings.load", 20, 21, "def load(self):");
    one("jobs.py", "_cache", 9, 9, "_cache = {}");
    one(
        "jobs.py",
        "größe",
        41,
        42,
        "def größe(müll: dict[str, int]) -> int:",
    );
    one(
        "config.rs",
        "Config",
        5,
        12,
        "/// Where the server listens.",
    );
    one("config.rs", "Config::load", 27, 31, "/// Reads a file.");
    one("config.rs", "config", 47, 48, "#[macro_export]");
    one(
        "server.go",
        "Server.Handle",
        33,
        39,
        "// Handle answers one request.",
    );
    // The constructor is part of the class.
    one(
        "UserService.java",
        "UserService",
        6,
        32,
        "/** Manages users. */",
    );
    one("UserService.java", "find", 15, 23, "/** Finds one. */");
    one("Mailer.php", "Mailer", 9, 29, "/**");
    assert_eq!(
        extracted("buffer.c", "buffer_push")
            .iter()
            .map(|e| (e.0, e.1))
            .collect::<Vec<_>>(),
        [(23, 23), (25, 31)]
    );
    assert_eq!(extracted("config.rs", "load").len(), 2);
    assert!(extracted("store.ts", "Stor").is_empty());
    assert!(extracted("store.ts", "").is_empty());
}

#[test]
fn markdown_headings() {
    let source = "---\ntitle: x\n---\n# One\ntext\n\n```sh\n# not a heading\n```\n## Two ##\na\nThree\n-----\nb\n# Four\n- item\n---\n";
    let path = Path::new("README.md");
    let o = outline(path, source);
    assert!(o.parsed && o.language.is_none());
    let heads: Vec<_> = o
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.start, s.end))
        .collect();
    assert_eq!(
        heads,
        [
            ("One", 4, 14),
            ("Two", 10, 11),
            ("Three", 12, 14),
            ("Four", 15, 17)
        ]
    );
    assert_eq!(extract(path, source, "Two")[0].1, "## Two ##\na");
}

#[test]
fn markdown_nested_fences_and_byte_order_mark() {
    let source = "\u{feff}# A\n````md\n```sh\n# no\n```\n# no\n````\n## B\n```\n```js\n# no\n```\n## C\n```inline``` text\n## D\n";
    let o = outline(Path::new("a.md"), source);
    let names: Vec<&str> = o.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["A", "B", "C", "D"]);
}

/// Name, parent and exported of every symbol.
fn names(file: &str, source: &str) -> Vec<(String, Option<String>, bool)> {
    let symbols = outline(Path::new(file), source).symbols;
    symbols
        .into_iter()
        .map(|s| (s.name, s.parent, s.exported))
        .collect()
}

#[test]
fn cpp_operators_specializations_and_access() {
    let source = "class A {\n  int hidden();\npublic:\n  bool operator<(const A& o) const;\n  A* operator->();\n  int operator()(int x) { return x; }\n  template <class T> void open(T t);\nprivate:\n  void closed();\n};\ntemplate <> struct Hash<A, int> { int get(); };\nstruct n::B { int f(); };\n";
    let a = |n: &str, open| (n.to_string(), Some("A".to_string()), open);
    assert_eq!(
        names("a.hpp", source),
        [
            ("A".into(), None, true),
            a("hidden", false),
            a("operator<", true),
            a("operator->", true),
            a("operator()", true),
            a("open", true),
            a("closed", false),
            ("Hash".into(), None, true),
            ("get".into(), Some("Hash".into()), true),
            ("B".into(), Some("n".into()), true),
            ("f".into(), Some("n.B".into()), true),
        ]
    );
    for name in [
        "operator()",
        "A::operator()",
        "A::operator<",
        "A::open()",
        "Hash.get",
    ] {
        assert_eq!(extract(Path::new("a.hpp"), source, name).len(), 1, "{name}");
    }
}

#[test]
fn rust_impls_for_unnamed_types_keep_a_parent() {
    let source = "impl<T> Zero for [T] {\n    fn zero(&self) {}\n}\nimpl Zero for (\n    u8,\n    u16,\n) {\n    fn r#zero(&self) {}\n}\nimpl Zero for &'static str {\n    fn zero(&self) {}\n}\n";
    let parents: Vec<_> = names("a.rs", source)
        .into_iter()
        .map(|n| n.1.unwrap())
        .collect();
    assert_eq!(parents, ["[T]", "(u8, u16)", "str"]);
    assert_eq!(extract(Path::new("a.rs"), source, "[T].zero")[0].0.start, 2);
}

#[test]
fn declarations_with_unusual_names() {
    let shown = |file: &str, source: &str| {
        let o = outline(Path::new(file), source);
        let lines: Vec<String> = render_outline(Path::new(file), &o)
            .lines()
            .skip(1)
            .map(String::from)
            .collect();
        let names: Vec<String> = o.symbols.into_iter().map(|s| s.name).collect();
        (lines, names)
    };
    let text = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        shown(
            "a.ts",
            "export const { useUser, get: load } = api;\nconst { no } = api;\n"
        ),
        (
            text(&["1 export const { useUser, get: load } = api"]),
            text(&["useUser", "load"])
        )
    );
    assert_eq!(
        shown("a.go", "package a\n\nvar A, B = 1, 2\n").0,
        ["3 var A, B = 1, 2"]
    );
    assert_eq!(shown("a.py", "type Alias[T] = list[T]\n").1, ["Alias"]);
    assert_eq!(
        shown("a.cpp", "namespace a::b {\nint f();\n}\n").0,
        ["1-3 namespace a::b", "  2 int f()"]
    );
}

#[test]
fn deep_nesting_in_a_signature_does_not_overflow_the_stack() {
    let deep = format!("{}1{}", "(".repeat(50_000), ")".repeat(50_000));
    let o = outline(Path::new("a.py"), &format!("def f(a={deep}):\n    pass\n"));
    assert_eq!(o.symbols[0].name, "f");
}

#[test]
fn types_with_thousands_of_members_are_quick() {
    let started = std::time::Instant::now();
    let lines = |f: &dyn Fn(usize) -> String| (0..10_000).map(f).collect::<String>();
    let class = format!(
        "class A {{\npublic:\n{}}};\n",
        lines(&|i| format!("  int m{i}(int a);\n"))
    );
    assert_eq!(outline(Path::new("a.hpp"), &class).symbols.len(), 10_001);
    let fields = format!("struct A {{\n{}}};\n", lines(&|i| format!("  int x{i};\n")));
    assert_eq!(outline(Path::new("a.c"), &fields).symbols.len(), 1);
    let comments = format!("{}fn f() {{}}\n", lines(&|i| format!("// {i}\n")));
    assert_eq!(outline(Path::new("a.rs"), &comments).symbols.len(), 1);
    // Took minutes when every member looked at all members before it.
    assert!(started.elapsed().as_secs() < 20);
}

#[test]
fn never_panics_on_odd_input() {
    let deep = format!("{}1{}", "(".repeat(20_000), ")".repeat(20_000));
    let files = [
        "a.js", "a.ts", "a.tsx", "a.py", "a.rs", "a.go", "a.java", "a.c", "a.h", "a.cpp", "a.php",
        "a.md", "a.txt", "noext",
    ];
    let odd = [
        "",
        "\n",
        "\r\n\r\n",
        "\0\u{1}\0",
        "\u{feff}",
        "}}}}{{{{((",
        "class",
        "fn (",
        "def f(\n",
        "/* open",
        "\"",
        "# ",
        "日本語 = 1\n",
        "<?php class",
        &deep,
    ];
    for f in files {
        for s in odd {
            let o = outline(Path::new(f), s);
            render_outline(Path::new(f), &o);
            assert_eq!(o.lines, s.lines().count());
            extract(Path::new(f), s, "f");
            extract(Path::new(f), s, ".");
        }
    }
}

#[test]
fn syntax_errors_keep_what_is_readable() {
    let source = "def good():\n    return 1\n\ndef bad():\n    x = = 2\n\nclass Fine:\n    def m(self):\n        pass\n";
    let o = outline(Path::new("a.py"), source);
    assert!(!o.parsed);
    assert!(o.symbols.iter().any(|s| s.name == "good"));
    assert!(o.symbols.iter().any(|s| s.name == "Fine"));
    assert!(render_outline(Path::new("a.py"), &o).contains("may be incomplete"));
}

#[test]
fn unsupported_and_huge_files_say_so() {
    let o = outline(Path::new("a.toml"), "[a]\nb = 1\n");
    assert!(!o.parsed && o.symbols.is_empty() && o.lines == 2);
    assert!(render_outline(Path::new("a.toml"), &o).ends_with("not parsed: read the file"));
    let huge = "int x;\n".repeat(700_000);
    let o = outline(Path::new("a.c"), &huge);
    assert!(!o.parsed && o.symbols.is_empty());
}

#[test]
fn long_signatures_are_cut() {
    let args: Vec<String> = (0..200).map(|i| format!("argument_{i}: int")).collect();
    let o = outline(
        Path::new("a.py"),
        &format!("def f({}):\n    pass\n", args.join(",\n    ")),
    );
    assert!(o.symbols[0].signature.ends_with('…') && o.symbols[0].signature.chars().count() <= 301);
}

fn numbered(n: usize) -> String {
    (1..=n)
        .map(|i| format!("this is line number {i} of the file\n"))
        .collect()
}

#[test]
fn deltas() {
    let old = numbered(100);
    assert_eq!(delta(&old, &old), Delta::Unchanged);
    let new = old.replace("number 50 of", "number fifty of");
    let Delta::Changed {
        hunks,
        added,
        removed,
    } = delta(&old, &new)
    else {
        panic!()
    };
    assert_eq!((added, removed), (1, 1));
    let expected = "@@ -48,5 +48,5 @@\n this is line number 48 of the file\n this is line number 49 of the file\n-this is line number 50 of the file\n+this is line number fifty of the file\n this is line number 51 of the file\n this is line number 52 of the file\n";
    assert_eq!(hunks, expected);
    // Appending counts only what is new.
    let Delta::Changed { added, removed, .. } = delta(&old, &format!("{old}more\n")) else {
        panic!()
    };
    assert_eq!((added, removed), (1, 0));
}

#[test]
fn delta_falls_back_to_the_file() {
    assert_eq!(delta("", &numbered(10)), Delta::Full);
    assert_eq!(delta(&numbered(10), ""), Delta::Full);
    assert_eq!(delta("a\nb\n", "a\nc\n"), Delta::Full);
    let old = numbered(100);
    // Every line differs by its ending.
    assert_eq!(delta(&old, &old.replace('\n', "\r\n")), Delta::Full);
    // Half of the lines changed.
    let new: String = old
        .lines()
        .enumerate()
        .map(|(i, l)| {
            if i % 2 == 0 {
                format!("{l}!\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    assert_eq!(delta(&old, &new), Delta::Full);
}

#[test]
fn delta_of_huge_unrelated_files_is_quick() {
    let started = std::time::Instant::now();
    let a: String = (0..200_000).map(|i| format!("{i}\n")).collect();
    let b: String = (0..200_000).rev().map(|i| format!("{i}\n")).collect();
    let c: String = (300_000..500_000).map(|i| format!("{i}\n")).collect();
    assert_eq!(delta(&a, &c), Delta::Full);
    assert_eq!(delta(&a, &b), Delta::Full);
    // The largest diff that is still computed, at its worst: reversed lines.
    let half = 9_999;
    let (a, b): (String, String) = (
        (0..half).map(|i| format!("{i}\n")).collect(),
        (0..half).rev().map(|i| format!("{i}\n")).collect(),
    );
    assert_eq!(delta(&a, &b), Delta::Full);
    assert!(started.elapsed().as_secs() < 10);
}
