//! Which file depends on which, from imports and symbol use.
use crate::index::is_test;
use std::collections::{BTreeMap, HashMap, HashSet};

/// A name defined in more files than this says nothing about which one is meant.
const MAX_OWNERS: usize = 5;
const DAMPING: f64 = 0.85;

/// A parsed file. `modules` and `idents` are newline-separated.
pub(crate) struct Node {
    pub path: String,
    pub family: String,
    pub modules: String,
    pub idents: String,
    pub defs: Vec<String>,
}

pub(crate) struct Graph {
    pub nodes: Vec<Node>,
    pub rank: Vec<f64>,
    /// How many other files use a symbol of a file.
    pub uses: HashMap<(usize, String), usize>,
    /// Weighted dependencies of each file.
    out: Vec<BTreeMap<usize, f64>>,
}

impl Graph {
    /// `nodes` must be sorted by path.
    pub fn new(nodes: Vec<Node>) -> Self {
        let mut owners: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            for d in &n.defs {
                let list = owners.entry((&n.family, d)).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
        }
        // How many files use each defined name: one that is used everywhere but imported nowhere is a builtin.
        let mut users: HashMap<(&str, &str), usize> = HashMap::new();
        for n in &nodes {
            for name in n.idents.lines() {
                let key = (n.family.as_str(), name);
                if owners.contains_key(&key) {
                    *users.entry(key).or_default() += 1;
                }
            }
        }
        let rarity = |n: &Node, name: &str| {
            // One more than there are, so that a name used in every file still weighs something.
            let share = users.get(&(n.family.as_str(), name)).copied().unwrap_or(1) as f64
                / (nodes.len() + 1) as f64;
            -share.ln() / (nodes.len() as f64).ln().max(1.0)
        };
        let modules = Modules::new(&nodes);
        let mut out = vec![BTreeMap::new(); nodes.len()];
        let mut uses = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            let imported: HashSet<usize> = n
                .modules
                .lines()
                .flat_map(|m| modules.resolve(n, m))
                .filter(|t| *t != i)
                .collect();
            let edges: &mut BTreeMap<usize, f64> = &mut out[i];
            // Importing a Go package or a wildcard reaches every file in it: only use tells which.
            if n.family != "go" && imported.len() <= 40 {
                for t in &imported {
                    *edges.entry(*t).or_default() += 1.0;
                }
            }
            for name in n.idents.lines() {
                let Some(all) = owners.get(&(n.family.as_str(), name)) else {
                    continue;
                };
                if all.contains(&i) {
                    continue;
                }
                let near: Vec<usize> = all
                    .iter()
                    .copied()
                    .filter(|o| imported.contains(o))
                    .collect();
                let (targets, weight) = match near.len() {
                    0 if all.len() > MAX_OWNERS || all.iter().any(|o| is_test(&nodes[*o].path)) => {
                        continue
                    }
                    // JavaScript and Python cannot use a name of another file without importing it.
                    0 if matches!(n.family.as_str(), "js" | "py") => (all, 0.05),
                    0 => (all, 0.5 * rarity(n, name)),
                    _ => (&near, 1.0),
                };
                for t in targets {
                    *edges.entry(*t).or_default() += weight / targets.len() as f64;
                    *uses.entry((*t, name.to_string())).or_default() += 1;
                }
            }
        }
        let rank = rank(&out);
        Graph {
            nodes,
            rank,
            uses,
            out,
        }
    }

    /// Files next to this one with a share of 0..=1: dependencies count more than users.
    pub fn neighbours(&self, path: &str) -> Vec<(&str, f64)> {
        let Ok(i) = self.nodes.binary_search_by(|n| n.path.as_str().cmp(path)) else {
            return vec![];
        };
        let users: BTreeMap<usize, f64> = self
            .out
            .iter()
            .enumerate()
            .filter_map(|(u, e)| Some((u, *e.get(&i)?)))
            .collect();
        let mut near = vec![];
        for (edges, trust) in [(&self.out[i], 1.0), (&users, 0.6)] {
            let top = edges.values().copied().fold(0.0, f64::max);
            near.extend(
                edges
                    .iter()
                    .map(|(t, w)| (self.nodes[*t].path.as_str(), trust * w / top)),
            );
        }
        near.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        near.truncate(8);
        near
    }
}

fn rank(out: &[BTreeMap<usize, f64>]) -> Vec<f64> {
    let n = out.len().max(1) as f64;
    let mut rank = vec![1.0 / n; out.len()];
    for _ in 0..30 {
        let mut next = vec![0.0; out.len()];
        let mut loose = 0.0;
        for (edges, r) in out.iter().zip(&rank) {
            let sum: f64 = edges.values().sum();
            if sum == 0.0 {
                loose += r;
            }
            for (t, w) in edges {
                next[*t] += DAMPING * r * w / sum;
            }
        }
        for v in &mut next {
            *v += (1.0 - DAMPING + DAMPING * loose) / n;
        }
        rank = next;
    }
    rank
}

/// Finds the file behind an import.
struct Modules<'a> {
    nodes: &'a [Node],
    /// Family and path without extension; `a/index`, `a/mod`, `a/__init__` also as `a`.
    exact: HashMap<(&'a str, &'a str), usize>,
    by_name: HashMap<(&'a str, &'a str), Vec<(&'a str, usize)>>,
    /// Go and Java packages: folder name, then the files of each folder with that name.
    packages: HashMap<(&'a str, &'a str), BTreeMap<&'a str, Vec<usize>>>,
}

impl<'a> Modules<'a> {
    fn new(nodes: &'a [Node]) -> Self {
        let mut m = Modules {
            nodes,
            exact: HashMap::new(),
            by_name: HashMap::new(),
            packages: HashMap::new(),
        };
        for (i, n) in nodes.iter().enumerate() {
            let family = n.family.as_str();
            let stem = strip_extension(&n.path);
            let (dir, name) = stem.rsplit_once('/').unwrap_or(("", stem));
            if matches!(family, "go" | "java") {
                let folders = m.packages.entry((family, last(dir))).or_default();
                folders.entry(dir).or_default().push(i);
            }
            let mut names = vec![stem];
            if matches!(name, "index" | "mod" | "__init__") && !dir.is_empty() {
                names.push(dir);
            }
            for full in names {
                m.exact.entry((family, full)).or_insert(i);
                m.by_name
                    .entry((family, last(full)))
                    .or_default()
                    .push((full, i));
            }
        }
        m
    }

    fn resolve(&self, from: &Node, module: &str) -> Vec<usize> {
        let family = from.family.as_str();
        let dir = from.path.rsplit_once('/').map_or("", |p| p.0);
        let one = |i: Option<usize>| i.into_iter().collect::<Vec<_>>();
        match family {
            "go" => {
                // The import path ends with the package folder.
                let Some(folders) = self.packages.get(&(family, last(module))) else {
                    return vec![];
                };
                let best = folders.iter().max_by_key(|(d, _)| {
                    let same = shared(d.rsplit('/'), module.rsplit('/'));
                    (
                        same,
                        shared(d.split('/'), dir.split('/')),
                        std::cmp::Reverse(**d),
                    )
                });
                best.map(|(_, files)| files.clone()).unwrap_or_default()
            }
            "py" => {
                let dots = module.len() - module.trim_start_matches('.').len();
                let path = module[dots..].replace('.', "/");
                if dots == 0 {
                    return one(self.suffix(from, &path, 0));
                }
                let mut base = dir;
                for _ in 1..dots {
                    base = base.rsplit_once('/').map_or("", |p| p.0);
                }
                one(self
                    .exact
                    .get(&(family, tidy(base, &path).as_str()))
                    .copied())
            }
            "java" => match module.strip_suffix(".*") {
                Some(package) => {
                    let package = package.replace('.', "/");
                    let tail = format!("/{package}");
                    let folders = self.packages.get(&(family, last(&package)));
                    let files = folders
                        .into_iter()
                        .flatten()
                        .filter(|(d, _)| **d == package || d.ends_with(&tail))
                        .flat_map(|(_, files)| files.iter().copied())
                        .collect::<Vec<_>>();
                    // `import static a.B.*` names a class.
                    if files.is_empty() {
                        one(self.suffix(from, &package, 0))
                    } else {
                        files
                    }
                }
                None => {
                    let path = module.replace('.', "/");
                    // A nested class or static member is in the file of its class.
                    let outer = || self.suffix(from, path.rsplit_once('/')?.0, 0);
                    one(self.suffix(from, &path, 0).or_else(outer))
                }
            },
            "php" if module.contains('\\') => {
                one(self.suffix(from, &module.trim_start_matches('\\').replace('\\', "/"), 1))
            }
            "rs" => one(self.suffix(from, module, 0)),
            _ => {
                // C headers and PHP includes keep their extension; TypeScript imports may say `.js`.
                let known = [
                    ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".h", ".hpp", ".hh", ".php",
                    ".inc",
                ];
                let path = known
                    .iter()
                    .find_map(|e| module.strip_suffix(e))
                    .unwrap_or(module);
                let local = module.starts_with('.') || family != "js";
                if local {
                    if let Some(i) = self
                        .header(from, module, dir)
                        .or(self.exact.get(&(family, tidy(dir, path).as_str())).copied())
                    {
                        return vec![i];
                    }
                    if family == "js" {
                        return vec![];
                    }
                }
                // Aliases such as `@/lib/api` or `src/lib/api`; a bare `react` is a package.
                let path = path.trim_start_matches(['@', '~', '/']);
                let aliased = module.starts_with("@/") || module.starts_with('~');
                if family == "js" && !aliased && !path.contains('/') {
                    vec![]
                } else {
                    // The scope of a workspace package is not a folder: `@acme/utils`.
                    let scoped = !aliased && family == "js" && module.starts_with('@');
                    one(self.suffix(from, path, usize::from(scoped)))
                }
            }
        }
    }

    /// `foo.h` next to `foo.c` has the same stem: match the full name first.
    fn header(&self, from: &Node, module: &str, dir: &str) -> Option<usize> {
        if from.family != "c" {
            return None;
        }
        let want = tidy(dir, module);
        if let Ok(i) = self.nodes.binary_search_by(|n| n.path.as_str().cmp(&want)) {
            return Some(i);
        }
        let path = tidy("", module);
        let tail = format!("/{path}");
        self.by_name
            .get(&("c", last(strip_extension(&path))))?
            .iter()
            .map(|(_, i)| *i)
            .filter(|i| self.nodes[*i].path == path || self.nodes[*i].path.ends_with(&tail))
            .max_by_key(|i| {
                let near = shared(self.nodes[*i].path.split('/'), from.path.split('/'));
                (near, std::cmp::Reverse(*i))
            })
    }

    /// The file whose path ends with `path`; `optional` leading folders may be missing. Closest to the importer wins.
    fn suffix(&self, from: &Node, path: &str, optional: usize) -> Option<usize> {
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let need = parts.len().saturating_sub(optional).max(1);
        let list = self.by_name.get(&(from.family.as_str(), *parts.last()?))?;
        // Python starts an absolute import outside of packages: `import json` is not `pkg/json.py`.
        let inside_package = |full: &str| {
            let root = full.strip_suffix(path).and_then(|p| p.strip_suffix('/'));
            from.family == "py" && root.is_some_and(|r| self.exact.contains_key(&("py", r)))
        };
        list.iter()
            .filter(|(full, _)| !inside_package(full))
            .map(|(full, i)| {
                (
                    shared(full.rsplit('/'), parts.iter().rev().copied()),
                    shared(full.split('/'), from.path.split('/')),
                    *i,
                )
            })
            .filter(|(same, ..)| *same >= need)
            .max_by_key(|(same, near, i)| (*same, *near, std::cmp::Reverse(*i)))
            .map(|(.., i)| i)
    }
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// How many leading items two sequences have in common.
fn shared<'x>(a: impl Iterator<Item = &'x str>, b: impl Iterator<Item = &'x str>) -> usize {
    a.zip(b).take_while(|(x, y)| x == y).count()
}

fn strip_extension(path: &str) -> &str {
    let name = path.rfind('/').map_or(0, |i| i + 1);
    let path = path.strip_suffix(".d.ts").unwrap_or(path);
    path[name..]
        .rfind('.')
        .filter(|i| *i > 0)
        .map_or(path, |i| &path[..name + i])
}

/// `a/b` + `../c` -> `a/c`
fn tidy(dir: &str, path: &str) -> String {
    let mut out: Vec<&str> = vec![];
    for p in dir.split('/').chain(path.split('/')) {
        match p {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    out.join("/")
}
