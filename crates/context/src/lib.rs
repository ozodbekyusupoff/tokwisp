//! Code understanding: outlines, symbol extraction, an incremental project index, search and deltas.
//! Repository content is data. Nothing here executes it.
mod delta;
mod graph;
mod index;
mod syntax;

pub use delta::delta;
pub use index::Index;
pub use syntax::{extract, language, outline, render_outline};

use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    JavaScript,
    TypeScript,
    Tsx,
    Python,
    Rust,
    Go,
    Java,
    C,
    Cpp,
    Php,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Symbol {
    pub name: String,
    /// "function", "method", "class", "interface", "type", "enum", "const", "module", ...
    pub kind: String,
    /// 1-based, inclusive.
    pub start: usize,
    pub end: usize,
    /// One line, no body.
    pub signature: String,
    pub parent: Option<String>,
    pub exported: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Outline {
    pub language: Option<Lang>,
    pub symbols: Vec<Symbol>,
    pub imports: Vec<String>,
    pub lines: usize,
    /// False when the language is unsupported or the source has syntax errors: symbols is then empty or best effort.
    /// Markdown headings count as parsed, with no `language`.
    pub parsed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hit {
    /// Relative to the project root, with `/` separators.
    pub path: PathBuf,
    pub line: usize,
    pub end: usize,
    pub score: f64,
    pub text: String,
    pub symbol: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct IndexStats {
    pub files: usize,
    pub symbols: usize,
    pub updated: usize,
    pub removed: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Delta {
    Unchanged,
    /// Unified-diff hunks with new-file line numbers.
    Changed {
        hunks: String,
        added: usize,
        removed: usize,
    },
    /// The diff would not be shorter than the file: send the file.
    Full,
}
