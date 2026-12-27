//! Tree-sitter parsing: symbols, imports and identifiers of one file.
use crate::{Lang, Outline, Symbol};
use std::collections::HashSet;
use std::ops::{ControlFlow, Range};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tree_sitter::{Node, ParseOptions, Parser, Tree, TreeCursor};

/// Larger sources are not parsed: the outline would cost more time than it saves.
const MAX_SOURCE: usize = 4 << 20;
/// Safety valve for inputs that make the parser crawl.
const MAX_PARSE_TIME: Duration = Duration::from_secs(5);
/// Deeper nesting is generated or hostile input; it must not overflow the stack.
const MAX_DEPTH: u16 = 300;
const MAX_SIGNATURE: usize = 300;
/// shortcut: comments and attributes further above a definition than this many are not part of its doc,
/// because each step to a previous sibling costs more in a long run of them.
const MAX_DOC: usize = 200;
/// Declarations up to this length are shown whole.
const SHORT: usize = 100;

pub(crate) struct Def {
    pub symbol: Symbol,
    /// First line of the attached doc comment, decorators or attributes.
    pub doc: usize,
    /// Nested functions and private constants: found by name, left out of outlines.
    pub local: bool,
    pub name_at: usize,
}

pub(crate) struct Ident {
    pub at: Range<usize>,
    pub line: usize,
}

#[derive(Default)]
pub(crate) struct Parsed {
    pub lang: Option<Lang>,
    pub defs: Vec<Def>,
    pub imports: Vec<String>,
    /// Module names or paths behind `imports`, for the dependency graph.
    pub modules: Vec<String>,
    pub idents: Vec<Ident>,
    pub parsed: bool,
}

pub fn language(path: &Path) -> Option<Lang> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "js" | "jsx" | "mjs" | "cjs" => Lang::JavaScript,
        "ts" | "mts" | "cts" => Lang::TypeScript,
        "tsx" => Lang::Tsx,
        "py" | "pyi" | "pyw" => Lang::Python,
        "rs" => Lang::Rust,
        "go" => Lang::Go,
        "java" => Lang::Java,
        "c" | "h" => Lang::C,
        "cc" | "cpp" | "cxx" | "c++" | "hh" | "hpp" | "hxx" | "h++" | "ipp" | "inl" => Lang::Cpp,
        "php" | "phtml" => Lang::Php,
        _ => return None,
    })
}

pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["md", "mdx", "markdown"].contains(&e.to_ascii_lowercase().as_str()))
}

fn tree(lang: Lang, src: &str) -> Option<Tree> {
    let grammar = match lang {
        Lang::JavaScript => tree_sitter_javascript::LANGUAGE,
        Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX,
        Lang::Python => tree_sitter_python::LANGUAGE,
        Lang::Rust => tree_sitter_rust::LANGUAGE,
        Lang::Go => tree_sitter_go::LANGUAGE,
        Lang::Java => tree_sitter_java::LANGUAGE,
        Lang::C => tree_sitter_c::LANGUAGE,
        Lang::Cpp => tree_sitter_cpp::LANGUAGE,
        Lang::Php => tree_sitter_php::LANGUAGE_PHP,
    };
    let mut parser = Parser::new();
    parser.set_language(&grammar.into()).ok()?;
    let started = Instant::now();
    let mut stop = |_: &_| match started.elapsed() > MAX_PARSE_TIME {
        true => ControlFlow::Break(()),
        false => ControlFlow::Continue(()),
    };
    let bytes = src.as_bytes();
    parser.parse_with_options(
        &mut |i, _| bytes.get(i..).unwrap_or_default(),
        None,
        Some(ParseOptions::new().progress_callback(&mut stop)),
    )
}

pub(crate) fn parse(path: &Path, src: &str) -> Parsed {
    if src.len() > MAX_SOURCE || src.contains('\0') {
        return Parsed {
            lang: language(path),
            ..Default::default()
        };
    }
    if is_markdown(path) {
        return markdown(src);
    }
    let Some(mut lang) = language(path) else {
        return Parsed::default();
    };
    let Some(mut tree) = tree(lang, src) else {
        return Parsed {
            lang: Some(lang),
            ..Default::default()
        };
    };
    // A `.h` file may be C++: only the content can tell.
    if lang == Lang::C
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("h"))
    {
        let marks = [
            "class ",
            "namespace ",
            "template<",
            "template <",
            "public:",
            "private:",
            "protected:",
            "using ",
        ];
        let cpp = src
            .lines()
            .any(|l| marks.iter().any(|m| l.trim_start().starts_with(m)));
        if cpp || tree.root_node().has_error() {
            if let Some(t) =
                self::tree(Lang::Cpp, src).filter(|t| cpp || !t.root_node().has_error())
            {
                (lang, tree) = (Lang::Cpp, t);
            }
        }
    }
    let mut line_starts = vec![0];
    line_starts.extend(
        src.bytes()
            .enumerate()
            .filter(|(_, b)| *b == b'\n')
            .map(|(i, _)| i + 1),
    );
    let mut walk = Walk {
        src,
        lang,
        line_starts,
        out: Parsed::default(),
        exported: HashSet::new(),
    };
    let root = tree.root_node();
    walk.visit(&mut root.walk(), &Ctx::default());
    let Walk {
        mut out, exported, ..
    } = walk;
    for d in &mut out.defs {
        let s = &mut d.symbol;
        s.exported |= !d.local && s.parent.is_none() && exported.contains(&s.name);
        d.local |= s.kind == "const" && !s.exported;
    }
    out.lang = Some(lang);
    out.parsed = !root.has_error();
    out
}

#[derive(Clone, Default)]
struct Ctx<'t> {
    parent: Option<Rc<str>>,
    /// Wrapper (export, decorator, template, ...) whose range belongs to the definition inside it.
    outer: Option<Node<'t>>,
    /// Keyword to put before a member of a grouped declaration.
    prefix: &'static str,
    in_type: bool,
    exported: bool,
    /// Inside a function body.
    local: bool,
    /// After `private:` or `protected:`, or before any access label of a C++ class.
    hidden: bool,
    depth: u16,
}

#[derive(PartialEq)]
enum Body {
    Type,
    Module,
    Function,
    Plain,
}

struct Found<'t> {
    name: Node<'t>,
    rename: Option<String>,
    kind: &'static str,
    exported: bool,
    /// The signature stops here.
    sig_end: usize,
    signature: Option<String>,
    scope: Option<String>,
    body: Body,
}

impl<'t> Found<'t> {
    fn new(name: Node<'t>, kind: &'static str, exported: bool, sig_end: usize, body: Body) -> Self {
        Found {
            name,
            rename: None,
            kind,
            exported,
            sig_end,
            signature: None,
            scope: None,
            body,
        }
    }
}

struct Walk<'s> {
    src: &'s str,
    lang: Lang,
    line_starts: Vec<usize>,
    out: Parsed,
    /// JavaScript names exported apart from their declaration.
    exported: HashSet<String>,
}

const COMMENTS: [&str; 3] = ["comment", "line_comment", "block_comment"];
const ATTACHED: [&str; 6] = [
    "decorator",
    "annotation",
    "marker_annotation",
    "attribute_item",
    "attribute_list",
    "attribute_declaration",
];

fn attached(kind: &str) -> bool {
    COMMENTS.contains(&kind) || ATTACHED.contains(&kind)
}

fn is_ident(n: Node) -> bool {
    n.child_count() == 0
        && (n.kind().ends_with("identifier")
            || n.kind() == "shorthand_property_identifier_pattern"
            || (n.is_named() && n.kind() == "name"))
}

fn is_function(n: Node) -> bool {
    matches!(
        n.kind(),
        "arrow_function" | "function_expression" | "generator_function"
    )
}

/// `Foo<T>`, `a::Foo`, `&Foo`, `*Foo[T]` -> `Foo`; slices and tuples have no name and stay as written.
fn base_type(text: &str) -> &str {
    if text.trim_start_matches('&').starts_with(['[', '(', '<']) {
        return text;
    }
    let text = text.split(['<', '[']).next().unwrap_or(text);
    let text = text.rsplit("::").next().unwrap_or(text).trim();
    text.rsplit([' ', '&', '*']).next().unwrap_or(text)
}

fn unquote(s: &str) -> &str {
    s.trim_matches(['"', '\'', '`', '<', '>'])
}

impl<'s> Walk<'s> {
    fn text(&self, n: Node) -> &'s str {
        &self.src[n.byte_range()]
    }

    /// 1-based line of a byte offset.
    fn line(&self, byte: usize) -> usize {
        self.line_starts.partition_point(|s| *s <= byte)
    }

    fn has(&self, n: Node, kinds: &[&str], texts: &[&str]) -> bool {
        (0..n.child_count()).filter_map(|i| n.child(i)).any(|c| {
            kinds.contains(&c.kind())
                && (texts.is_empty() || self.text(c).split_whitespace().any(|w| texts.contains(&w)))
        })
    }

    fn visit<'t>(&mut self, cur: &mut TreeCursor<'t>, ctx: &Ctx<'t>) {
        let n = cur.node();
        if is_ident(n) {
            self.out.idents.push(Ident {
                at: n.byte_range(),
                line: n.start_position().row + 1,
            });
            return;
        }
        if ctx.depth >= MAX_DEPTH || !cur.goto_first_child() {
            return;
        }
        let mut inner = Ctx {
            outer: None,
            depth: ctx.depth + 1,
            ..ctx.clone()
        };
        if self.import(n, ctx) {
            inner.local = true;
        } else {
            let found = self.define(n, ctx);
            if found.is_empty() {
                self.enter(n, ctx, &mut inner);
            }
            for (i, f) in found.into_iter().enumerate() {
                let parent = join(ctx.parent.as_deref(), f.scope.as_deref());
                let name = f.rename.clone().unwrap_or_else(|| {
                    let name = self.text(f.name).trim_matches(['"', '\'']);
                    name.strip_prefix("r#").unwrap_or(name).to_string()
                });
                if i == 0 && f.body != Body::Plain {
                    inner.parent = join(parent.as_deref(), Some(&name)).map(Into::into);
                    inner.in_type = f.body == Body::Type;
                    inner.local |= f.body == Body::Function;
                    inner.prefix = "";
                    inner.hidden = n.kind() == "class_specifier";
                    inner.exported = match self.lang {
                        Lang::JavaScript | Lang::TypeScript | Lang::Tsx => {
                            f.exported && f.body != Body::Function
                        }
                        Lang::Java => matches!(f.kind, "interface" | "annotation"),
                        Lang::Rust => f.kind == "trait",
                        _ => false,
                    };
                }
                self.push(n, ctx, f, name, parent);
            }
        }
        loop {
            self.visit(cur, &inner);
            if cur.node().kind() == "access_specifier" {
                inner.hidden = !self.text(cur.node()).starts_with("public");
            }
            if !cur.goto_next_sibling() {
                break;
            }
        }
        cur.goto_parent();
    }

    /// Nodes that define nothing themselves but change what their children mean.
    fn enter<'t>(&mut self, n: Node<'t>, ctx: &Ctx<'t>, inner: &mut Ctx<'t>) {
        let outer = ctx.outer.or(Some(n));
        match n.kind() {
            "export_statement" => {
                (inner.outer, inner.exported) = (outer, true);
                for i in 0..n.named_child_count() as u32 {
                    let Some(clause) = n.named_child(i).filter(|c| c.kind() == "export_clause")
                    else {
                        continue;
                    };
                    for j in 0..clause.named_child_count() as u32 {
                        if let Some(name) = clause
                            .named_child(j)
                            .and_then(|s| s.child_by_field_name("name"))
                        {
                            self.exported.insert(self.text(name).to_string());
                        }
                    }
                }
            }
            "decorated_definition"
            | "template_declaration"
            | "expression_statement"
            | "ambient_declaration" => {
                inner.outer = outer;
            }
            "lexical_declaration"
            | "variable_declaration"
            | "type_declaration"
            | "const_declaration"
            | "var_declaration" => {
                let members = (0..n.named_child_count() as u32)
                    .filter_map(|i| n.named_child(i))
                    .filter(|c| !attached(c.kind()) && !c.kind().ends_with("modifier"))
                    .count();
                let grouped = (0..n.child_count())
                    .filter_map(|i| n.child(i))
                    .any(|c| c.kind() == "(");
                if members == 1 && !grouped && !self.has(n, &["var_spec_list"], &[]) {
                    inner.outer = outer;
                } else {
                    inner.prefix = match self.text(n).split_whitespace().next() {
                        Some("const") => "const ",
                        Some("let") => "let ",
                        Some("var") => "var ",
                        Some("type") => "type ",
                        _ => "",
                    };
                }
            }
            "var_spec_list" => inner.prefix = "var ",
            "impl_item" => {
                if let Some(t) = n.child_by_field_name("type") {
                    inner.parent = join(
                        ctx.parent.as_deref(),
                        Some(&one_line(base_type(self.text(t)))),
                    )
                    .map(Into::into);
                }
                inner.in_type = true;
                inner.exported = n.child_by_field_name("trait").is_some();
            }
            "arrow_function"
            | "function_expression"
            | "generator_function"
            | "closure_expression"
            | "func_literal"
            | "lambda_expression"
            | "anonymous_function"
            | "object_creation_expression" => {
                let called = n
                    .parent()
                    .filter(|p| p.kind() == "parenthesized_expression")
                    .and_then(|p| p.parent());
                if ctx.local || !called.is_some_and(|c| c.kind() == "call_expression") {
                    (inner.local, inner.exported, inner.in_type) = (true, false, false);
                }
            }
            _ => {}
        }
    }

    fn import(&mut self, n: Node, ctx: &Ctx) -> bool {
        let text = |w: &Self| w.signature(n, n.start_byte(), n.end_byte());
        let (shown, modules) = match (self.lang, n.kind()) {
            (
                Lang::JavaScript | Lang::TypeScript | Lang::Tsx,
                "import_statement" | "export_statement",
            ) => {
                let source = n.child_by_field_name("source").or_else(|| {
                    let clause = n
                        .named_child(0)
                        .filter(|c| c.kind() == "import_require_clause")?;
                    clause.child_by_field_name("source")
                });
                let Some(source) = source else { return false };
                (
                    Some(text(self)),
                    vec![unquote(self.text(source)).to_string()],
                )
            }
            (Lang::JavaScript | Lang::TypeScript | Lang::Tsx, "call_expression") => {
                if let Some(module) = self.required(n) {
                    self.out.modules.push(module);
                }
                return false;
            }
            (
                Lang::Python,
                "import_statement" | "import_from_statement" | "future_import_statement",
            ) => {
                let base = n.child_by_field_name("module_name").map(|m| self.text(m));
                let mut modules: Vec<String> = base.iter().map(|m| m.to_string()).collect();
                let mut c = n.walk();
                for name in n.children_by_field_name("name", &mut c) {
                    let name = self.text(name.child_by_field_name("name").unwrap_or(name));
                    modules.push(match base {
                        Some(b) if b.ends_with('.') => format!("{b}{name}"),
                        Some(b) => format!("{b}.{name}"),
                        None => name.to_string(),
                    });
                }
                (Some(text(self)), modules)
            }
            (Lang::Rust, "use_declaration" | "extern_crate_declaration") => {
                let t = text(self);
                let library = ["use std::", "use core::", "use alloc::"];
                if library.iter().any(|l| t.contains(l)) {
                    self.out.imports.push(t);
                    return true;
                }
                let mut modules: Vec<String> = t
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .filter(|w| {
                        !matches!(
                            *w,
                            "" | "pub" | "use" | "crate" | "self" | "super" | "as" | "std" | "core"
                        )
                    })
                    .map(Into::into)
                    .collect();
                modules.dedup();
                (Some(t), modules)
            }
            (Lang::Rust, "mod_item") if n.child_by_field_name("body").is_none() => {
                let name = n
                    .child_by_field_name("name")
                    .map(|m| self.text(m).to_string());
                (Some(text(self)), name.into_iter().collect())
            }
            (Lang::Go, "import_spec") => {
                let path = n
                    .child_by_field_name("path")
                    .map(|p| unquote(self.text(p)).to_string());
                (Some(text(self)), path.into_iter().collect())
            }
            (Lang::Java, "import_declaration") => {
                let t = text(self);
                let module = t.split_whitespace().last().unwrap_or("").to_string();
                (Some(t), vec![module])
            }
            (Lang::C | Lang::Cpp, "preproc_include") => {
                let Some(path) = n.child_by_field_name("path") else {
                    return false;
                };
                (
                    Some(one_line(self.text(path))),
                    vec![unquote(self.text(path)).to_string()],
                )
            }
            (Lang::Php, "namespace_use_declaration") => {
                let t = text(self);
                let names = t
                    .trim_start_matches("use ")
                    .split([',', '{', '}'])
                    .filter_map(|p| p.split_whitespace().next());
                (Some(t.clone()), names.map(Into::into).collect())
            }
            (
                Lang::Php,
                "require_expression"
                | "require_once_expression"
                | "include_expression"
                | "include_once_expression",
            ) => {
                let t = text(self);
                let module = t
                    .split(['\'', '"'])
                    .nth(1)
                    .map(|m| m.trim_start_matches('/').to_string());
                ((!ctx.local).then_some(t), module.into_iter().collect())
            }
            _ => return false,
        };
        self.out.imports.extend(shown);
        self.out.modules.extend(modules);
        true
    }

    /// Module of `require("x")` or `import("x")`.
    fn required(&self, call: Node) -> Option<String> {
        let f = call.child_by_field_name("function")?;
        if self.text(f) != "require" && f.kind() != "import" {
            return None;
        }
        let arg = call.child_by_field_name("arguments")?.named_child(0)?;
        (arg.kind() == "string").then(|| unquote(self.text(arg)).to_string())
    }

    fn define<'t>(&mut self, n: Node<'t>, c: &Ctx<'t>) -> Vec<Found<'t>> {
        let found = match self.lang {
            Lang::JavaScript | Lang::TypeScript | Lang::Tsx => {
                let pattern = n
                    .child_by_field_name("name")
                    .filter(|p| c.exported && !c.local && p.kind() == "object_pattern");
                if let Some(p) = pattern.filter(|_| n.kind() == "variable_declarator") {
                    // `export const { useUser, get: load } = api` defines each name.
                    let mut cur = p.walk();
                    return p
                        .named_children(&mut cur)
                        .map(|x| x.child_by_field_name("value").unwrap_or(x))
                        .filter(|x| is_ident(*x))
                        .map(|x| Found::new(x, "const", true, p.end_byte(), Body::Plain))
                        .collect();
                }
                self.define_js(n, c)
            }
            Lang::C | Lang::Cpp => return self.define_c(n, c),
            Lang::Go => return self.define_go(n, c),
            Lang::Java => return self.define_java(n, c),
            Lang::Python => self.define_python(n, c),
            Lang::Rust => self.define_rust(n, c),
            Lang::Php => self.define_php(n, c),
        };
        found.into_iter().collect()
    }

    fn define_js<'t>(&mut self, n: Node<'t>, c: &Ctx<'t>) -> Option<Found<'t>> {
        let field = |f| n.child_by_field_name(f);
        let end = field("body").map_or(n.end_byte(), |b| b.start_byte());
        let open =
            c.exported && !self.has(n, &["accessibility_modifier"], &["private", "protected"]);
        let named = |kind, body| Some(Found::new(field("name")?, kind, open, end, body));
        match n.kind() {
            "function_declaration" | "generator_function_declaration" | "function_signature" => {
                named("function", Body::Function)
            }
            "class_declaration" | "abstract_class_declaration" => named("class", Body::Type),
            "interface_declaration" => named("interface", Body::Type),
            "enum_declaration" => named("enum", Body::Plain),
            "type_alias_declaration" => named("type", Body::Plain),
            "internal_module" | "module" if n.is_named() => named("module", Body::Module),
            "method_definition" | "method_signature" | "abstract_method_signature" if c.in_type => {
                let mut f = named("method", Body::Function)?;
                f.exported &= f.name.kind() != "private_property_identifier";
                Some(f)
            }
            "public_field_definition" | "field_definition" | "pair" if c.in_type => {
                let value = field("value").filter(|v| is_function(*v))?;
                let name = field("name").or(field("property")).or(field("key"))?;
                let open = open && name.kind() != "private_property_identifier";
                Some(Found::new(
                    name,
                    "method",
                    open,
                    body_start(value),
                    Body::Function,
                ))
            }
            "export_statement" => {
                let value = field("value")?;
                let kind = match value.kind() {
                    "identifier" => {
                        self.exported.insert(self.text(value).to_string());
                        return None;
                    }
                    k if is_function(value) || k == "class" => {
                        if k == "class" {
                            "class"
                        } else {
                            "function"
                        }
                    }
                    _ => "const",
                };
                let mut f = Found::new(value, kind, true, body_start(value), Body::Plain);
                f.body = match kind {
                    "function" => Body::Function,
                    "class" => Body::Type,
                    _ if value.kind() == "object" => Body::Type,
                    _ => Body::Plain,
                };
                match value.child_by_field_name("name") {
                    Some(name) => f.name = name,
                    None => f.rename = Some("default".into()),
                }
                Some(f)
            }
            "variable_declarator" => {
                let name = field("name")?;
                let value = field("value");
                if !c.local && value.is_some_and(|v| self.required(v).is_some()) {
                    let whole = c.outer.unwrap_or(n);
                    self.out.imports.push(self.signature(
                        whole,
                        whole.start_byte(),
                        whole.end_byte(),
                    ));
                    return None;
                }
                if name.kind() != "identifier" {
                    return None;
                }
                let value = match value {
                    Some(v) => v,
                    None if c.local => return None,
                    None => {
                        return Some(Found::new(
                            name,
                            "const",
                            c.exported,
                            n.end_byte(),
                            Body::Plain,
                        ))
                    }
                };
                self.assigned(name, value, c)
            }
            "assignment_expression" if !c.local => {
                let (left, right) = (field("left")?, field("right")?);
                let target = self.text(left);
                if target == "module.exports" {
                    if right.kind() == "identifier" {
                        self.exported.insert(self.text(right).to_string());
                        return None;
                    }
                    if right.kind() == "object" {
                        for i in 0..right.named_child_count() as u32 {
                            let Some(p) = right.named_child(i) else {
                                continue;
                            };
                            let name = p.child_by_field_name("value").unwrap_or(p);
                            if matches!(name.kind(), "identifier" | "shorthand_property_identifier")
                            {
                                self.exported.insert(self.text(name).to_string());
                            }
                        }
                        let mut f = Found::new(left, "const", true, right.start_byte(), Body::Type);
                        f.rename = Some("module.exports".into());
                        return Some(f);
                    }
                    let mut f = self
                        .assigned(left, right, c)
                        .filter(|f| f.kind != "const")?;
                    f.exported = true;
                    match right.child_by_field_name("name") {
                        Some(name) => f.name = name,
                        None => f.rename = Some("default".into()),
                    }
                    return Some(f);
                }
                let (object, name) = (
                    left.child_by_field_name("object")?,
                    left.child_by_field_name("property")?,
                );
                let owner = self.text(object);
                let mut f = self.assigned(name, right, c)?;
                if owner == "exports" || owner == "module.exports" {
                    f.exported = true;
                    return Some(f);
                }
                let owner = owner.strip_suffix(".prototype").unwrap_or(owner);
                let plain = owner
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '$');
                (f.kind == "function" && plain && owner != "this" && owner != "window").then(|| {
                    (f.kind, f.scope) = ("method", Some(owner.to_string()));
                    f
                })
            }
            _ => None,
        }
    }

    /// `name = value`: what the value is decides the kind.
    fn assigned<'t>(&self, name: Node<'t>, value: Node<'t>, c: &Ctx<'t>) -> Option<Found<'t>> {
        if is_function(value) {
            return Some(Found::new(
                name,
                "function",
                c.exported,
                body_start(value),
                Body::Function,
            ));
        }
        if value.kind() == "class" {
            return Some(Found::new(
                name,
                "class",
                c.exported,
                body_start(value),
                Body::Type,
            ));
        }
        if c.local {
            // `const onSave = useCallback(() => ...)` is looked up by name like any handler.
            let hook = value
                .child_by_field_name("function")
                .is_some_and(|f| self.text(f).ends_with("useCallback"));
            return hook
                .then(|| Found::new(name, "function", false, value.start_byte(), Body::Function));
        }
        let body = if value.kind() == "object" {
            Body::Type
        } else {
            Body::Plain
        };
        Some(Found::new(
            name,
            "const",
            c.exported,
            value.start_byte(),
            body,
        ))
    }

    fn define_python<'t>(&self, n: Node<'t>, c: &Ctx<'t>) -> Option<Found<'t>> {
        let field = |f| n.child_by_field_name(f);
        let end = field("body").map_or(n.end_byte(), |b| b.start_byte());
        let public = |name: Node| {
            let t = self.text(name);
            !t.starts_with('_') || (t.starts_with("__") && t.ends_with("__"))
        };
        match n.kind() {
            "function_definition" => {
                let name = field("name")?;
                let kind = if c.in_type { "method" } else { "function" };
                Some(Found::new(
                    name,
                    kind,
                    public(name) && !c.local,
                    end,
                    Body::Function,
                ))
            }
            "class_definition" => {
                let name = field("name")?;
                Some(Found::new(
                    name,
                    "class",
                    public(name) && !c.local,
                    end,
                    Body::Type,
                ))
            }
            "type_alias_statement" => {
                // `type Alias[T] = ...` is named `Alias`.
                let mut name = field("left")?;
                while let Some(first) = name.named_child(0) {
                    name = first;
                }
                Some(Found::new(name, "type", public(name), end, Body::Plain))
            }
            "assignment" if !c.local && !c.in_type => {
                let name = field("left").filter(|l| l.kind() == "identifier")?;
                let t = self.text(name);
                let constant = public(name)
                    && t.chars().any(char::is_uppercase)
                    && !t.chars().any(char::is_lowercase);
                let end = field("right").map_or(end, |v| v.start_byte());
                Some(Found::new(name, "const", constant, end, Body::Plain))
            }
            _ => None,
        }
    }

    fn define_rust<'t>(&self, n: Node<'t>, c: &Ctx<'t>) -> Option<Found<'t>> {
        let field = |f| n.child_by_field_name(f);
        let end = field("body").map_or(n.end_byte(), |b| b.start_byte());
        let open = !c.local && (c.exported || self.has(n, &["visibility_modifier"], &[]));
        let named = |kind, body| Some(Found::new(field("name")?, kind, open, end, body));
        match n.kind() {
            "function_item" | "function_signature_item" => named(
                if c.in_type { "method" } else { "function" },
                Body::Function,
            ),
            "struct_item" => named("struct", Body::Plain),
            "union_item" => named("union", Body::Plain),
            "enum_item" => named("enum", Body::Plain),
            "trait_item" => named("trait", Body::Type),
            "type_item" if !c.in_type => named("type", Body::Plain),
            "mod_item" => named("module", Body::Module),
            "const_item" | "static_item" if !c.local => {
                let end = field("value").map_or(end, |v| v.start_byte());
                Some(Found::new(field("name")?, "const", open, end, Body::Plain))
            }
            "macro_definition" => {
                let mut f = named("macro", Body::Plain)?;
                f.exported = n
                    .prev_sibling()
                    .is_some_and(|p| self.text(p).contains("macro_export"));
                f.sig_end = f.name.end_byte();
                Some(f)
            }
            _ => None,
        }
    }

    fn define_go<'t>(&self, n: Node<'t>, c: &Ctx<'t>) -> Vec<Found<'t>> {
        let field = |f| n.child_by_field_name(f);
        let end = field("body").map_or(n.end_byte(), |b| b.start_byte());
        let public = |name: Node| self.text(name).starts_with(char::is_uppercase) && !c.local;
        let named = |kind, end, body| {
            field("name").map(|name| Found::new(name, kind, public(name), end, body))
        };
        let one = match n.kind() {
            "function_declaration" => named("function", end, Body::Function),
            "method_declaration" => named("method", end, Body::Function).map(|mut f| {
                let receiver = field("receiver").map_or("", |r| self.text(r));
                f.scope = Some(base_type(receiver.trim_matches(['(', ')'])).to_string());
                f
            }),
            "method_elem" => named("method", end, Body::Plain),
            "type_spec" | "type_alias" => field("type").and_then(|t| match t.kind() {
                "struct_type" => named("struct", t.start_byte() + "struct".len(), Body::Plain),
                "interface_type" => {
                    named("interface", t.start_byte() + "interface".len(), Body::Type)
                }
                _ => named("type", end, Body::Plain),
            }),
            "const_spec" | "var_spec" if !c.local => {
                let mut cur = n.walk();
                let end = field("value").map_or(end, |v| v.start_byte());
                let names = n
                    .children_by_field_name("name", &mut cur)
                    .filter(|x| x.kind() == "identifier");
                return names
                    .map(|x| Found::new(x, "const", public(x), end, Body::Plain))
                    .collect();
            }
            _ => None,
        };
        one.into_iter().collect()
    }

    fn define_java<'t>(&self, n: Node<'t>, c: &Ctx<'t>) -> Vec<Found<'t>> {
        let field = |f| n.child_by_field_name(f);
        let end = field("body").map_or(n.end_byte(), |b| b.start_byte());
        let open = !c.local && (c.exported || self.has(n, &["modifiers"], &["public"]));
        let named = |kind, body| field("name").map(|name| Found::new(name, kind, open, end, body));
        let one = match n.kind() {
            "class_declaration" => named("class", Body::Type),
            "record_declaration" => named("record", Body::Type),
            "interface_declaration" => named("interface", Body::Type),
            "annotation_type_declaration" => named("annotation", Body::Type),
            "enum_declaration" => named("enum", Body::Type),
            "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration" => named("method", Body::Function),
            "constant_declaration" | "field_declaration" => {
                if n.kind() == "field_declaration"
                    && !(self.has(n, &["modifiers"], &["static"])
                        && self.has(n, &["modifiers"], &["final"]))
                {
                    return vec![];
                }
                let mut cur = n.walk();
                let declarators: Vec<_> =
                    n.children_by_field_name("declarator", &mut cur).collect();
                return declarators
                    .iter()
                    .filter_map(|d| {
                        let end = d
                            .child_by_field_name("value")
                            .map_or(d.end_byte(), |v| v.start_byte());
                        Some(Found::new(
                            d.child_by_field_name("name")?,
                            "const",
                            open,
                            end,
                            Body::Plain,
                        ))
                    })
                    .collect();
            }
            _ => None,
        };
        one.into_iter().collect()
    }

    fn define_php<'t>(&self, n: Node<'t>, c: &Ctx<'t>) -> Option<Found<'t>> {
        let field = |f| n.child_by_field_name(f);
        let end = field("body").map_or(n.end_byte(), |b| b.start_byte());
        let open = !c.local && !self.has(n, &["visibility_modifier"], &["private", "protected"]);
        let named = |kind, body| Some(Found::new(field("name")?, kind, open, end, body));
        match n.kind() {
            "function_definition" => named("function", Body::Function),
            "class_declaration" => named("class", Body::Type),
            "interface_declaration" => named("interface", Body::Type),
            "trait_declaration" => named("trait", Body::Type),
            "enum_declaration" => named("enum", Body::Type),
            "method_declaration" => named("method", Body::Function),
            "const_element" => {
                let holder = n.parent()?;
                let open = !self.has(holder, &["visibility_modifier"], &["private", "protected"]);
                Some(Found::new(
                    n.named_child(0)?,
                    "const",
                    open,
                    n.named_child(0)?.end_byte(),
                    Body::Plain,
                ))
            }
            _ => None,
        }
    }

    fn define_c<'t>(&self, n: Node<'t>, c: &Ctx<'t>) -> Vec<Found<'t>> {
        let field = |f| n.child_by_field_name(f);
        let body = field("body");
        let end = body.map_or(n.end_byte(), |b| b.start_byte());
        let open = !c.local && !self.has(n, &["storage_class_specifier"], &["static"]) && !c.hidden;
        let one = match n.kind() {
            "function_definition" | "declaration" | "field_declaration" => {
                let mut cur = n.walk();
                let mut found = vec![];
                for d in n.children_by_field_name("declarator", &mut cur) {
                    let Some((name, scope, function)) = self.declared(d) else {
                        continue;
                    };
                    if function && !(c.local && n.kind() == "declaration") {
                        let end = (0..n.child_count())
                            .filter_map(|i| n.child(i))
                            .find(|c| c.kind() == "field_initializer_list")
                            .map_or(end, |l| l.start_byte());
                        let kind = if c.in_type || scope.is_some() {
                            "method"
                        } else {
                            "function"
                        };
                        let body = if n.kind() == "function_definition" {
                            Body::Function
                        } else {
                            Body::Plain
                        };
                        let mut f = Found::new(name, kind, open, end, body);
                        f.scope = scope;
                        found.push(f);
                    } else if !function && n.kind() == "declaration" && !c.local {
                        let constant = self.has(n, &["type_qualifier"], &["const", "constexpr"]);
                        let end = d
                            .child_by_field_name("value")
                            .map_or(end, |v| v.start_byte());
                        let mut f = Found::new(name, "const", open && constant, end, Body::Plain);
                        f.scope = scope;
                        found.push(f);
                    }
                }
                return found;
            }
            "type_definition" => {
                let Some(t) = field("type") else {
                    return vec![];
                };
                let kind = match t.kind() {
                    "struct_specifier" => "struct",
                    "union_specifier" => "union",
                    "enum_specifier" => "enum",
                    _ => "type",
                };
                let whole = t.child_by_field_name("body").is_some();
                let mut cur = n.walk();
                return n
                    .children_by_field_name("declarator", &mut cur)
                    .filter_map(|d| {
                        let (name, ..) = self.declared(d)?;
                        let kind = if whole { kind } else { "type" };
                        let mut f = Found::new(name, kind, !c.local, n.end_byte(), Body::Plain);
                        f.signature = (whole && n.byte_range().len() > SHORT)
                            .then(|| format!("typedef {kind} {{…}} {}", self.text(name)));
                        Some(f)
                    })
                    .collect();
            }
            "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier"
                if body.is_some() =>
            {
                let kind = n.kind().trim_end_matches("_specifier");
                let kind = ["struct", "union", "enum", "class"]
                    .into_iter()
                    .find(|k| *k == kind)
                    .unwrap_or("struct");
                // `Foo<int>` specializes `Foo`, `a::Foo` is defined outside of `a`.
                field("name")
                    .and_then(|name| self.declared(name))
                    .map(|(name, scope, _)| {
                        let open = !c.local && !c.hidden;
                        let mut f = Found::new(name, kind, open, end, Body::Type);
                        f.scope = scope;
                        f
                    })
            }
            "namespace_definition" => {
                field("name").map(|name| Found::new(name, "module", true, end, Body::Module))
            }
            "alias_declaration" => {
                field("name").map(|name| Found::new(name, "type", open, n.end_byte(), Body::Plain))
            }
            "concept_definition" => {
                field("name").map(|name| Found::new(name, "type", true, n.end_byte(), Body::Plain))
            }
            // A macro without a value is a header guard or a flag.
            "preproc_def" | "preproc_function_def" => match (field("name"), field("value")) {
                (Some(name), Some(value)) => {
                    let end = if value.byte_range().len() > SHORT {
                        value.start_byte()
                    } else {
                        value.end_byte()
                    };
                    Some(Found::new(name, "macro", true, end, Body::Plain))
                }
                _ => None,
            },
            _ => None,
        };
        // `typedef struct Foo { } Foo;` is one definition.
        one.into_iter()
            .filter(|f| {
                !self.out.defs.last().is_some_and(|d| {
                    d.symbol.name == self.text(f.name)
                        && n.parent().is_some_and(|p| p.kind() == "type_definition")
                })
            })
            .collect()
    }

    /// Name, scope and whether a C declarator declares a function.
    fn declared<'t>(&self, mut n: Node<'t>) -> Option<(Node<'t>, Option<String>, bool)> {
        let (mut function, mut scope) = (false, None::<String>);
        loop {
            let next = match n.kind() {
                "identifier" | "field_identifier" | "type_identifier" | "destructor_name"
                | "operator_name" | "operator_cast" | "primitive_type" => {
                    return Some((n, scope, function))
                }
                "qualified_identifier" => {
                    if let Some(s) = n.child_by_field_name("scope") {
                        scope = join(scope.as_deref(), Some(base_type(self.text(s))));
                    }
                    n.child_by_field_name("name")
                }
                "template_function" | "template_method" | "template_type" => {
                    n.child_by_field_name("name")
                }
                "function_declarator" => {
                    let d = n.child_by_field_name("declarator");
                    // `int (*callback)(int)` is a variable.
                    function = d.is_some_and(|d| d.kind() != "parenthesized_declarator");
                    d
                }
                _ => n
                    .child_by_field_name("declarator")
                    .or_else(|| n.named_child(n.named_child_count().checked_sub(1)? as u32)),
            };
            n = next?;
        }
    }

    fn push(&mut self, n: Node, ctx: &Ctx, f: Found, name: String, parent: Option<String>) {
        let outer = ctx.outer.unwrap_or(n);
        let mut noise = vec![];
        noise_spans(outer, f.sig_end, 0, &mut noise);
        let mut start = outer.start_byte();
        for span in &noise {
            if self.src[start..span.start.max(start)].trim().is_empty() {
                start = start.max(span.end);
            }
        }
        start += self.src[start..].len() - self.src[start..].trim_start().len();
        let short = matches!(f.kind, "const" | "struct" | "union" | "enum" | "type")
            && outer.byte_range().len() <= SHORT;
        let sig_end = if short { outer.end_byte() } else { f.sig_end };
        let signature = f
            .signature
            .unwrap_or_else(|| format!("{}{}", ctx.prefix, self.signature(outer, start, sig_end)));
        let last = outer.end_byte().max(start + 1);
        let symbol = Symbol {
            name,
            kind: f.kind.into(),
            start: self.line(start),
            // Some nodes include their final newline.
            end: self.line(
                start
                    + self.src[start..last.min(self.src.len())]
                        .trim_end()
                        .len()
                        .saturating_sub(1),
            ),
            signature,
            parent,
            exported: f.exported,
        };
        let doc = self.doc_start(outer);
        self.out.defs.push(Def {
            symbol,
            doc,
            local: ctx.local,
            name_at: f.name.start_byte(),
        });
    }

    /// First line of the comments and attributes directly above a definition.
    fn doc_start(&self, outer: Node) -> usize {
        let mut first = self.line(outer.start_byte());
        let mut node = outer;
        for _ in 0..MAX_DOC {
            // The Python grammar puts comments at the top of a block outside of it.
            let prev = node.prev_sibling().or_else(|| {
                node.parent()
                    .filter(|p| p.kind() == "block")?
                    .prev_sibling()
            });
            let Some(prev) = prev.filter(|p| attached(p.kind())) else {
                return first;
            };
            let text = self.text(prev).trim_end();
            let (start, end) = (
                prev.start_byte(),
                prev.start_byte() + text.len().saturating_sub(1),
            );
            let own_line = self.src[self.line_starts[self.line(start) - 1]..start]
                .trim()
                .is_empty();
            if self.line(end) + 1 < first || !(own_line || self.line(end) == first) {
                return first;
            }
            first = self.line(start);
            node = prev;
        }
        first
    }

    /// Source between two offsets on one line, without comments and decorators.
    fn signature(&self, n: Node, start: usize, end: usize) -> String {
        let mut noise = vec![];
        noise_spans(n, end, 0, &mut noise);
        let mut text = String::new();
        let mut at = start;
        for span in noise.into_iter().filter(|s| s.start >= start) {
            text.push_str(&self.src[at.min(span.start)..span.start]);
            // A comment separates tokens like the line break after it.
            text.push('\n');
            at = span.end;
        }
        text.push_str(&self.src[at.min(end)..end]);
        one_line(&text)
    }
}

fn join(parent: Option<&str>, name: Option<&str>) -> Option<String> {
    match (parent, name) {
        (Some(p), Some(n)) => Some(format!("{p}.{}", n.replace("::", "."))),
        (p, n) => p.or(n).map(|s| s.replace("::", ".")),
    }
}

/// Where the body of a function or class value starts; other values are left out of signatures.
fn body_start(value: Node) -> usize {
    value
        .child_by_field_name("body")
        .unwrap_or(value)
        .start_byte()
}

fn noise_spans(n: Node, end: usize, depth: u16, out: &mut Vec<Range<usize>>) {
    let mut cur = n.walk();
    for c in n.children(&mut cur) {
        if c.start_byte() >= end {
            break;
        }
        if attached(c.kind()) {
            out.push(c.byte_range());
        } else if c.child_count() > 0 && depth < MAX_DEPTH {
            noise_spans(c, end, depth + 1, out);
        }
    }
}

/// Joins lines the way a formatter would write them on one.
pub(crate) fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_SIGNATURE + 8));
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if !c.is_whitespace() {
            out.push(c);
            continue;
        }
        let mut broken = c == '\n';
        while let Some(w) = chars.next_if(|w| w.is_whitespace()) {
            broken |= w == '\n';
        }
        let closes = chars.peek().is_some_and(|n| matches!(n, ')' | ']' | '>'));
        if broken && (closes || chars.peek() == Some(&'}')) && out.ends_with(',') {
            out.pop();
        }
        let glued =
            broken && (closes || out.ends_with(['(', '[', '<']) || chars.peek() == Some(&'.'));
        if !glued {
            out.push(' ');
        }
        if out.len() > MAX_SIGNATURE * 4 {
            break;
        }
    }
    let mut end = out.trim_end();
    loop {
        let cut = end
            .strip_suffix("=>")
            .or_else(|| end.strip_suffix(['{', '=', ':', ';', ',']))
            .map(str::trim_end);
        match cut {
            Some(shorter) if !shorter.is_empty() => end = shorter,
            _ => break,
        }
    }
    clip(end, MAX_SIGNATURE)
}

pub(crate) fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.to_string(),
    }
}

/// Headings with the section each one covers.
fn markdown(src: &str) -> Parsed {
    let lines: Vec<&str> = src.trim_start_matches('\u{feff}').lines().collect();
    let mut heads: Vec<(usize, usize, String)> = vec![]; // line, level, title
    let mut fence: Option<(char, usize)> = None;
    let mut first = 0;
    if lines.first().is_some_and(|l| l.trim_end() == "---") {
        first = lines
            .iter()
            .skip(1)
            .position(|l| l.trim_end() == "---")
            .map_or(0, |i| i + 2);
    }
    for (i, line) in lines.iter().enumerate().skip(first) {
        let t = line.trim();
        let mark = t.chars().next().filter(|c| matches!(c, '`' | '~'));
        let rest = t.trim_start_matches(|c| Some(c) == mark);
        let mark = mark.map(|c| (c, t.len() - rest.len())).filter(|m| m.1 >= 3);
        match (fence, mark) {
            // Only a bare fence of at least the same length closes a block.
            (Some(open), Some(m)) if open.0 == m.0 && m.1 >= open.1 && rest.is_empty() => {
                fence = None
            }
            (None, Some(m)) if !(m.0 == '`' && rest.contains('`')) => fence = Some(m),
            (None, None) => {
                let level = t.bytes().take_while(|b| *b == b'#').count();
                let indent = line.len() - line.trim_start().len();
                if (1..=6).contains(&level) && indent < 4 && t[level..].starts_with([' ', '\t']) {
                    heads.push((
                        i + 1,
                        level,
                        t[level..]
                            .trim()
                            .trim_end_matches('#')
                            .trim_end()
                            .to_string(),
                    ));
                } else if t.len() >= 3
                    && i > first
                    && (t.bytes().all(|b| b == b'=') || t.bytes().all(|b| b == b'-'))
                {
                    let above = lines[i - 1].trim();
                    let paragraph = !above.is_empty()
                        && !above.starts_with(['-', '*', '+', '|', '>', '#', '=', '`', '<']);
                    if paragraph {
                        heads.push((i, if t.starts_with('=') { 1 } else { 2 }, above.to_string()));
                    }
                }
            }
            _ => {}
        }
    }
    let mut open: Vec<(usize, String)> = vec![];
    let mut defs = vec![];
    for (i, (line, level, title)) in heads.iter().enumerate() {
        open.retain(|(l, _)| l < level);
        let end = heads[i + 1..]
            .iter()
            .find(|(_, l, _)| l <= level)
            .map_or(lines.len(), |(next, ..)| next - 1);
        defs.push(Def {
            symbol: Symbol {
                name: title.clone(),
                kind: "heading".into(),
                start: *line,
                end,
                signature: format!("{} {}", "#".repeat(*level), clip(title, MAX_SIGNATURE)),
                parent: open.last().map(|(_, t)| t.clone()),
                exported: true,
            },
            doc: *line,
            local: false,
            name_at: 0,
        });
        open.push((*level, title.clone()));
    }
    Parsed {
        defs,
        parsed: true,
        ..Default::default()
    }
}

pub fn outline(path: &Path, source: &str) -> Outline {
    let p = parse(path, source);
    Outline {
        language: p.lang,
        symbols: p
            .defs
            .into_iter()
            .filter(|d| !d.local)
            .map(|d| d.symbol)
            .collect(),
        imports: p.imports,
        lines: source.lines().count(),
        parsed: p.parsed,
    }
}

pub(crate) fn range(start: usize, end: usize) -> String {
    if start == end {
        start.to_string()
    } else {
        format!("{start}-{end}")
    }
}

/// One line per symbol; members are indented under their parent.
pub(crate) fn symbol_lines<'a>(symbols: impl IntoIterator<Item = &'a Symbol>) -> Vec<String> {
    let mut out = vec![];
    // Parents whose lines are above, innermost last.
    let mut open: Vec<(String, usize)> = vec![];
    let mut group: Option<&str> = None;
    for s in symbols {
        let within =
            |name: &str| parent_starts_with(s.parent.as_deref(), name) || s.kind == "heading";
        open.retain(|(name, end)| s.start <= *end && within(name));
        let inside = s
            .parent
            .as_deref()
            .is_some_and(|p| open.last().is_some_and(|(name, _)| name == p));
        let mut depth = open.len();
        if inside || s.parent.is_none() || s.signature.starts_with("func (") {
            group = None;
        } else {
            // Members written outside of their type (Rust impl, C++ `A::b`).
            if group != s.parent.as_deref() {
                out.push(format!(
                    "{}{}:",
                    "  ".repeat(depth),
                    s.parent.as_deref().unwrap_or_default()
                ));
                group = s.parent.as_deref();
            }
            depth += 1;
        }
        let line = format!(
            "{}{} {}",
            "  ".repeat(depth),
            range(s.start, s.end),
            s.signature
        );
        // `var a, b = 1, 2` is one line for two symbols.
        if out.last() != Some(&line) {
            out.push(line);
        }
        let path = if s.kind == "heading" {
            s.name.clone()
        } else {
            join(s.parent.as_deref(), Some(&s.name)).unwrap_or_default()
        };
        open.push((path, s.end));
    }
    out
}

fn parent_starts_with(parent: Option<&str>, name: &str) -> bool {
    parent.is_some_and(|p| {
        p.strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

pub fn render_outline(path: &Path, outline: &Outline) -> String {
    let mut out = format!("{} ({} lines)", path.display(), outline.lines);
    if !outline.parsed {
        out += if outline.symbols.is_empty() {
            "\nnot parsed: read the file"
        } else {
            "\nsyntax errors: this outline may be incomplete"
        };
    }
    if !outline.imports.is_empty() {
        out += "\nimports: ";
        out += &clip(&outline.imports.join("; "), 400);
    }
    for line in symbol_lines(&outline.symbols) {
        out.push('\n');
        out += &line;
    }
    out
}

/// `Class.method`, `Class::method`, `Class#method` -> (`Class`, `method`)
pub(crate) fn qualified(name: &str) -> (Option<String>, &str) {
    let name = name.trim();
    let name = match name.strip_suffix("()") {
        Some(called) if !called.ends_with("operator") => called,
        _ => name,
    };
    let cut = name
        .rfind(['.', '#', ':'])
        .filter(|i| *i > 0 && i + 1 < name.len());
    match cut {
        Some(i) => (
            Some(
                name[..i]
                    .trim_end_matches(':')
                    .replace("::", ".")
                    .replace('#', "."),
            ),
            &name[i + 1..],
        ),
        None => (None, name.strip_prefix(['#', '$']).unwrap_or(name)),
    }
}

/// Does a full parent path end with the (possibly shorter) one the caller gave?
pub(crate) fn parent_matches(parent: Option<&str>, wanted: &str) -> bool {
    parent.is_some_and(|p| {
        p == wanted
            || p.strip_suffix(wanted)
                .is_some_and(|rest| rest.ends_with('.'))
    })
}

pub(crate) fn slice_lines(source: &str, start: usize, end: usize) -> String {
    let text: String = source
        .split_inclusive('\n')
        .skip(start.saturating_sub(1))
        .take((end + 1).saturating_sub(start))
        .collect();
    text.trim_end_matches(['\n', '\r']).to_string()
}

pub fn extract(path: &Path, source: &str, symbol: &str) -> Vec<(Symbol, String)> {
    let defs = parse(path, source).defs;
    let (parent, name) = qualified(symbol);
    let whole = |d: &&Def| d.symbol.name == symbol;
    let part = |d: &&Def| {
        d.symbol.name.trim_start_matches('#') == name
            && parent
                .as_deref()
                .is_none_or(|p| parent_matches(d.symbol.parent.as_deref(), p))
    };
    let mut found: Vec<&Def> = defs.iter().filter(whole).collect();
    if found.is_empty() {
        found = defs.iter().filter(part).collect();
    }
    if found.iter().any(|d| !d.local) {
        found.retain(|d| !d.local);
    }
    let mut out: Vec<(Symbol, String)> = vec![];
    for d in found {
        // A Java constructor is already inside the class of the same name.
        if out
            .iter()
            .any(|(s, _)| s.start <= d.doc && d.symbol.end <= s.end)
        {
            continue;
        }
        let symbol = Symbol {
            start: d.doc,
            ..d.symbol.clone()
        };
        let text = slice_lines(source, symbol.start, symbol.end);
        out.push((symbol, text));
    }
    out
}
