//! Edits of users' config files. Comments, order and formatting of everything that is not ours stay as they are.
use jsonc_parser::cst::{CstInputValue, CstNode, CstObject, CstRootNode};
use jsonc_parser::ParseOptions;
use serde_json::{json, Value};
use toml_edit::{DocumentMut, Item, Table};

pub const NAME: &str = "tokwisp";
/// Windows editors put it in front of a file.
const BOM: char = '\u{feff}';

/// What we want one file to contain.
#[derive(Clone, Debug)]
pub enum Edit {
    Json(Json),
    /// Codex config.toml: `[mcp_servers.tokwisp]` that starts this program.
    Toml {
        command: String,
    },
    /// A file that is ours as a whole.
    Owned(String),
}

#[derive(Clone, Debug, Default)]
pub struct Json {
    /// (event, element of `hooks.<event>`)
    pub hooks: Vec<(&'static str, Value)>,
    /// Path of the object that holds the MCP servers, and our entry in it.
    pub mcp: Option<(Vec<&'static str>, Value)>,
    pub statusline: Statusline,
    /// Some hook files need a top-level `"version": 1`.
    pub versioned: bool,
}

#[derive(Clone, Debug, Default)]
pub enum Statusline {
    /// Leave whatever is there.
    #[default]
    Keep,
    /// Use ours if there is none.
    IfFree(String),
    /// Use ours; the caller has saved the previous command.
    Replace(String),
}

/// True for `<any path>/tokwisp <verb> ...` and `tw <verb> ...`, quoted or not.
/// A command line that runs something else too belongs to the user, who would lose the other part.
pub fn is_ours(command: &str, verb: &str) -> bool {
    let command = command.trim();
    let command = ["& ", "cmd /c "]
        .iter()
        .find_map(|p| command.strip_prefix(p))
        .unwrap_or(command);
    let command = [" || true", "; exit 0"]
        .iter()
        .find_map(|s| command.strip_suffix(s))
        .unwrap_or(command);
    let needle = format!(" {verb}");
    command.match_indices(&needle).any(|(at, _)| {
        let rest = &command[at + needle.len()..];
        (rest.is_empty() || rest.starts_with(' '))
            && !rest.contains([';', '|', '&', '\n'])
            && is_one_word(&command[..at])
            && is_our_program(&command[..at])
    })
}

/// One shell word: quoted as a whole, or without anything that would need quotes.
fn is_one_word(text: &str) -> bool {
    match text.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        Some(q) => {
            text.len() > 1
                && text.ends_with(q)
                && !text[1..text.len() - 1]
                    .replace(r"'\''", "")
                    .replace("''", "")
                    .contains(q)
        }
        None => !text.contains(|c: char| c.is_whitespace() || ";|&".contains(c)),
    }
}

fn is_our_program(path: &str) -> bool {
    let path = path.trim_matches(['"', '\'']);
    let name = path.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    matches!(name.strip_suffix(".exe").unwrap_or(&name), "tokwisp" | "tw")
}

fn is_our_handler(v: &Value) -> bool {
    if v["args"].is_array() {
        // No shell reads this form, so the path has no quotes.
        return v["args"][0] == "hook" && v["command"].as_str().is_some_and(is_our_program);
    }
    ["command", "bash", "powershell"]
        .iter()
        .filter_map(|k| v[k].as_str())
        .any(|c| is_ours(c, "hook"))
}

/// Ours alone, ours next to a handler the user added, or not ours.
fn has_ours(group: &Value) -> bool {
    is_our_handler(group)
        || group["hooks"]
            .as_array()
            .is_some_and(|h| h.iter().any(is_our_handler))
}

/// Event and command of each of our hooks in a settings file.
pub fn our_hooks(settings: &Value) -> Vec<(String, String)> {
    let mut out = vec![];
    for (event, groups) in settings["hooks"].as_object().into_iter().flatten() {
        for group in groups.as_array().into_iter().flatten() {
            let inner = group["hooks"].as_array().into_iter().flatten();
            for h in inner.chain([group]).filter(|h| is_our_handler(h)) {
                let command = json!([h["command"], h["args"], h["bash"], h["powershell"]]);
                out.push((event.clone(), command.to_string()));
            }
        }
    }
    out
}

fn is_our_server(v: &Value) -> bool {
    let words: Vec<&str> = [&v["command"], &v["args"]]
        .into_iter()
        .flat_map(|x| match x {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        })
        .collect();
    words.first().is_some_and(|p| is_our_program(p)) && words.get(1) == Some(&"mcp")
}

fn input(v: &Value) -> CstInputValue {
    match v {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => CstInputValue::Number(n.to_string()),
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(a) => CstInputValue::Array(a.iter().map(input).collect()),
        Value::Object(o) => {
            CstInputValue::Object(o.iter().map(|(k, v)| (k.clone(), input(v))).collect())
        }
    }
}

fn value(node: &CstNode) -> Value {
    node.to_serde_value().unwrap_or(Value::Null)
}

fn parse(text: &str) -> Result<(CstRootNode, CstObject), String> {
    let options = ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        ..Default::default()
    };
    let root = CstRootNode::parse(text.trim_start_matches(BOM), &options)
        .map_err(|e| format!("it is not valid JSON ({e})"))?;
    let object = root
        .object_value_or_create()
        .ok_or("its top level is not a JSON object")?;
    Ok((root, object))
}

fn child(parent: &CstObject, name: &str, create: bool) -> Result<Option<CstObject>, String> {
    match parent.get(name) {
        Some(p) => p
            .object_value()
            .map(Some)
            .ok_or(format!("\"{name}\" in it is not an object")),
        None if create => Ok(Some(parent.object_value_or_set(name))),
        None => Ok(None),
    }
}

fn descend(root: &CstObject, path: &[&str], create: bool) -> Result<Option<CstObject>, String> {
    let mut at = root.clone();
    for name in path {
        match child(&at, name, create)? {
            Some(next) => at = next,
            None => return Ok(None),
        }
    }
    Ok(Some(at))
}

/// Takes our handlers out of one element of `hooks.<event>`; drops the element when nothing else was in it.
fn drop_ours(node: CstNode) {
    if let Some(list) = node.as_object().and_then(|o| o.array_value("hooks")) {
        for h in list.elements() {
            if is_our_handler(&value(&h)) {
                h.remove();
            }
        }
        if !list.elements().is_empty() {
            return;
        }
    }
    node.remove();
}

fn set(object: &CstObject, key: &str, v: &Value) {
    match object.get(key) {
        Some(p) if p.value().map(|n| value(&n)).as_ref() == Some(v) => {}
        Some(p) => p.set_value(input(v)),
        None => {
            object.append(key, input(v));
        }
    }
}

fn apply_json(text: &str, want: &Json) -> Result<String, String> {
    let (doc, root) = parse(text)?;
    if want.versioned && root.get("version").is_none() {
        set(&root, "version", &json!(1));
    }
    if let Some(hooks) = child(&root, "hooks", !want.hooks.is_empty())? {
        let mut events: Vec<String> = hooks
            .properties()
            .iter()
            .filter_map(|p| p.decoded_name())
            .collect();
        for (event, _) in &want.hooks {
            if !events.iter().any(|e| e == event) {
                events.push(event.to_string());
            }
        }
        for event in events {
            let mut wanted: Vec<&Value> = want
                .hooks
                .iter()
                .filter(|(e, _)| *e == event)
                .map(|(_, v)| v)
                .collect();
            let Some(list) = (match hooks.get(&event) {
                Some(p) => p.array_value(),
                None => Some(hooks.array_value_or_set(&event)),
            }) else {
                if wanted.is_empty() {
                    continue;
                }
                return Err(format!("\"hooks.{event}\" in it is not a list"));
            };
            let ours: Vec<CstNode> = list
                .elements()
                .into_iter()
                .filter(|n| has_ours(&value(n)))
                .collect();
            if ours
                .iter()
                .map(value)
                .collect::<Vec<_>>()
                .iter()
                .collect::<Vec<_>>()
                == wanted
            {
                continue;
            }
            for node in ours {
                let v = value(&node);
                let only_ours = v["hooks"]
                    .as_array()
                    .is_none_or(|h| h.iter().all(is_our_handler));
                // Replacing in place keeps the position, which Codex uses to remember what the user trusted.
                match node.as_object() {
                    Some(o) if only_ours && !wanted.is_empty() => {
                        o.replace_with(input(wanted.remove(0)));
                    }
                    _ => drop_ours(node),
                }
            }
            for v in wanted {
                list.append(input(v));
            }
            if list.elements().is_empty() {
                hooks.get(&event).into_iter().for_each(|p| p.remove());
                if hooks.properties().is_empty() {
                    root.get("hooks").into_iter().for_each(|p| p.remove());
                }
            }
        }
    }
    if let Some((path, entry)) = &want.mcp {
        let servers = descend(&root, path, true)?.ok_or("its MCP section cannot be edited")?;
        match servers.get(NAME) {
            None => {
                servers.append(NAME, input(entry));
            }
            Some(p) => {
                let current = p.value().map(|n| value(&n)).unwrap_or(Value::Null);
                let object = p.object_value().filter(|_| is_our_server(&current)).ok_or(
                    "it already has a different MCP server named \"tokwisp\"; rename that one",
                )?;
                // Key by key, so that things the user added (env, disabled, ...) stay.
                for (k, v) in entry.as_object().into_iter().flatten() {
                    set(&object, k, v);
                }
            }
        }
    }
    if let Statusline::IfFree(command) | Statusline::Replace(command) = &want.statusline {
        match root.get("statusLine") {
            None => {
                root.append(
                    "statusLine",
                    input(&json!({"type": "command", "command": command})),
                );
            }
            Some(p) => {
                let current = p.value().map(|n| value(&n)).unwrap_or(Value::Null);
                let ours = is_ours(current["command"].as_str().unwrap_or(""), "statusline");
                if ours || matches!(want.statusline, Statusline::Replace(_)) {
                    match p.object_value() {
                        Some(o) => {
                            set(&o, "type", &json!("command"));
                            set(&o, "command", &json!(command));
                        }
                        None => p.set_value(input(&json!({"type": "command", "command": command}))),
                    }
                }
            }
        }
    }
    Ok(doc.to_string())
}

fn remove_json(
    text: &str,
    want: &Json,
    baseline: &Value,
    previous_statusline: Option<&str>,
) -> Result<String, String> {
    let (doc, root) = parse(text)?;
    // Empty containers go only where something of ours was, and only if they were not there before us.
    if let Some(hooks) = child(&root, "hooks", false)? {
        let mut any = false;
        for p in hooks.properties() {
            let (Some(event), Some(list)) = (p.decoded_name(), p.array_value()) else {
                continue;
            };
            let mut found = false;
            for node in list.elements() {
                if has_ours(&value(&node)) {
                    found = true;
                    drop_ours(node);
                }
            }
            any |= found;
            if found && list.elements().is_empty() && baseline["hooks"].get(&event).is_none() {
                p.remove();
            }
        }
        if any && hooks.properties().is_empty() && baseline.get("hooks").is_none() {
            root.get("hooks").into_iter().for_each(|p| p.remove());
        }
        if any && want.versioned && baseline.is_object() && baseline.get("version").is_none() {
            root.get("version").into_iter().for_each(|p| p.remove());
        }
    }
    if let Some((path, _)) = &want.mcp {
        if let Some(servers) = descend(&root, path, false)? {
            let ours = servers
                .get(NAME)
                .filter(|p| p.value().is_some_and(|n| is_our_server(&value(&n))));
            let depths = if ours.is_some() { path.len() } else { 0 };
            ours.into_iter().for_each(|p| p.remove());
            for depth in (1..=depths).rev() {
                let known = path[..depth]
                    .iter()
                    .try_fold(baseline, |v, k| v.get(k))
                    .is_some();
                let parent = descend(&root, &path[..depth - 1], false)?;
                let Some(p) = parent.and_then(|o| o.get(path[depth - 1])) else {
                    continue;
                };
                if !known && p.object_value().is_some_and(|o| o.properties().is_empty()) {
                    p.remove();
                }
            }
        }
    }
    if let Some(p) = root.get("statusLine") {
        let current = p.value().map(|n| value(&n)).unwrap_or(Value::Null);
        if is_ours(current["command"].as_str().unwrap_or(""), "statusline") {
            match (previous_statusline, p.object_value()) {
                (Some(old), Some(o)) => set(&o, "command", &json!(old)),
                _ => p.remove(),
            }
        }
    }
    Ok(doc.to_string())
}

fn parse_toml(text: &str) -> Result<DocumentMut, String> {
    text.trim_start_matches(BOM)
        .parse()
        .map_err(|e: toml_edit::TomlError| format!("it is not valid TOML ({})", e.message()))
}

fn toml_server(item: &Item) -> Value {
    let args: Vec<&str> = item
        .get("args")
        .and_then(Item::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    json!({"command": item.get("command").and_then(Item::as_str), "args": args})
}

fn apply_toml(text: &str, command: &str) -> Result<String, String> {
    let mut doc = parse_toml(text)?;
    let want = json!({"command": command, "args": ["mcp"]});
    let mut parent = Table::new();
    parent.set_implicit(true);
    let servers = doc
        .entry("mcp_servers")
        .or_insert(Item::Table(parent))
        .as_table_like_mut()
        .ok_or("\"mcp_servers\" in it is not a table")?;
    if let Some(current) = servers.get(NAME) {
        let current = toml_server(current);
        if current == want {
            return Ok(text.to_string());
        }
        if !is_our_server(&current) {
            return Err(
                "it already has a different MCP server named \"tokwisp\"; rename that one".into(),
            );
        }
    } else {
        servers.insert(NAME, Item::Table(Table::new()));
    }
    let entry = servers
        .get_mut(NAME)
        .and_then(Item::as_table_like_mut)
        .ok_or("\"mcp_servers.tokwisp\" is not a table")?;
    entry.insert("command", toml_edit::value(command));
    entry.insert(
        "args",
        toml_edit::value(toml_edit::Array::from_iter(["mcp"])),
    );
    Ok(doc.to_string())
}

fn remove_toml(text: &str) -> Result<String, String> {
    let mut doc = parse_toml(text)?;
    let Some(servers) = doc.get_mut("mcp_servers").and_then(Item::as_table_like_mut) else {
        return Ok(text.to_string());
    };
    if !servers
        .get(NAME)
        .is_some_and(|i| is_our_server(&toml_server(i)))
    {
        return Ok(text.to_string());
    }
    servers.remove(NAME);
    if servers.is_empty() {
        doc.remove("mcp_servers");
    }
    Ok(doc.to_string())
}

/// Gives an edited text the byte order mark and the line ends of the text it was made from.
fn dress(new: String, like: &str) -> String {
    let crlf = like.contains('\n') && like.matches('\n').count() == like.matches("\r\n").count();
    let new = if crlf {
        new.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        new
    };
    if like.starts_with(BOM) && !new.starts_with(BOM) {
        format!("{BOM}{new}")
    } else {
        new
    }
}

impl Edit {
    /// The file with our entries in it. Returns the same text when nothing has to change.
    pub fn apply(&self, text: &str) -> Result<String, String> {
        match self {
            Edit::Json(j) => apply_json(text, j).map(|new| dress(new, text)),
            Edit::Toml { command } => apply_toml(text, command).map(|new| dress(new, text)),
            Edit::Owned(s) => Ok(s.clone()),
        }
    }

    /// The file without our entries; None when it should be deleted. `baseline` is the file before we first touched it.
    pub fn remove(
        &self,
        text: &str,
        baseline: Option<&str>,
        existed: bool,
        previous_statusline: Option<&str>,
    ) -> Result<Option<String>, String> {
        let left = match self {
            Edit::Json(j) => {
                let old = baseline
                    .and_then(|b| parse(b).ok())
                    .and_then(|(_, o)| o.to_serde_value())
                    .unwrap_or(Value::Null);
                remove_json(text, j, &old, previous_statusline)?
            }
            Edit::Toml { .. } => remove_toml(text)?,
            Edit::Owned(_) => return Ok(None),
        };
        let left = dress(left, text);
        if !existed && left != text {
            let empty = match self {
                Edit::Json(_) => {
                    let v = parse(&left)?.1.to_serde_value().unwrap_or(Value::Null);
                    let comments = left.contains("//") || left.contains("/*");
                    !comments
                        && v.as_object().is_some_and(|o| {
                            o.iter().all(|(k, v)| k == "version" || *v == json!({}))
                        })
                }
                _ => left.trim().is_empty(),
            };
            if empty {
                return Ok(None);
            }
        }
        Ok(Some(left))
    }

    /// Does the file contain anything of ours?
    pub fn present(&self, text: &str) -> bool {
        self.remove(text, None, true, None)
            .is_ok_and(|left| left.as_deref() != Some(text))
    }

    /// One line per entry, for the plan the user approves.
    pub fn describe(&self) -> Vec<String> {
        match self {
            Edit::Json(j) => {
                let mut out = vec![];
                for (event, v) in &j.hooks {
                    let h = v["hooks"].get(0).unwrap_or(v);
                    let command = ["command", "bash", "powershell"]
                        .iter()
                        .find_map(|k| h[k].as_str());
                    let matcher = v["matcher"]
                        .as_str()
                        .map_or(String::new(), |m| format!(" [{m}]"));
                    out.push(format!("hook {event}{matcher}: {}", command.unwrap_or("")));
                }
                if let Some((path, v)) = &j.mcp {
                    let words: Vec<&str> = [&v["command"], &v["args"]]
                        .into_iter()
                        .flat_map(|x| match x {
                            Value::String(s) => vec![s.as_str()],
                            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
                            _ => vec![],
                        })
                        .collect();
                    out.push(format!("{}.{NAME}: {}", path.join("."), words.join(" ")));
                }
                if let Statusline::IfFree(c) | Statusline::Replace(c) = &j.statusline {
                    out.push(format!("status line: {c}"));
                }
                out
            }
            Edit::Toml { command } => vec![format!("mcp_servers.{NAME}: {command} mcp")],
            Edit::Owned(_) => vec!["new file".into()],
        }
    }
}

fn statusline(text: &str) -> Option<String> {
    read_json(text)?["statusLine"]["command"]
        .as_str()
        .map(Into::into)
}

/// The command of a status line that is not ours.
pub fn foreign_statusline(text: &str) -> Option<String> {
    statusline(text).filter(|c| !is_ours(c, "statusline"))
}

pub fn our_statusline(text: &str) -> bool {
    statusline(text).is_some_and(|c| is_ours(&c, "statusline"))
}

/// Any JSON file with comments, as a value.
pub fn read_json(text: &str) -> Option<Value> {
    parse(text).ok()?.1.to_serde_value()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want() -> Edit {
        Edit::Json(Json {
            hooks: vec![(
                "PostToolUse",
                json!({"matcher": "Bash", "hooks": [{"type": "command", "command": "/new/tokwisp hook claude post-tool-use", "timeout": 10}]}),
            )],
            mcp: Some((
                vec!["mcpServers"],
                json!({"command": "/new/tokwisp", "args": ["mcp"]}),
            )),
            statusline: Statusline::IfFree("/new/tokwisp statusline".into()),
            versioned: false,
        })
    }

    #[test]
    fn recognises_only_our_commands() {
        for ours in [
            "/usr/bin/tokwisp hook claude x",
            "tw hook codex pre-tool-use",
            "'/Users/a b/tokwisp' hook claude x",
            "\"C:/Program Files/tw.exe\" hook claude x",
            "& 'C:\\x\\tokwisp.exe' hook copilot x; exit 0",
            "'/opt/my hook dir/it'\\''s/tokwisp' hook claude x",
            "/x/tokwisp hook copilot x || true",
            "& 'C:\\it''s\\tokwisp.exe' hook copilot x; exit 0",
            "cmd /c \"C:\\a b\\tokwisp.exe\" hook codex x",
        ] {
            assert!(is_ours(ours, "hook"), "{ours}");
        }
        for other in [
            "rtk hook claude",
            "/x/not-tokwisp hook claude",
            "echo tokwisp hooks",
            "tokwisp hooked",
            "guard; /x/tokwisp hook claude x",
            "wrap.sh /x/tokwisp hook claude x",
            "'/a/guard' && '/x/tokwisp' hook claude x",
            "/x/tokwisp hook claude x; notify.sh",
            "/x/tokwisp hook claude x | tee log",
        ] {
            assert!(!is_ours(other, "hook"), "{other}");
        }
    }

    #[test]
    fn keeps_comments_and_is_idempotent() {
        let before = "{\n  // my model\n  \"model\": \"opus\", /* keep */\n  \"hooks\": {\n    \"PostToolUse\": [\n      { \"matcher\": \"Edit\", \"hooks\": [{ \"type\": \"command\", \"command\": \"fmt\" }] }, // mine\n    ],\n  },\n}\n";
        let edit = want();
        let after = edit.apply(before).unwrap();
        assert!(
            after.contains("// my model")
                && after.contains("/* keep */")
                && after.contains("// mine")
        );
        assert!(after.contains("/new/tokwisp hook"));
        assert_eq!(edit.apply(&after).unwrap(), after);
        let left = edit
            .remove(&after, Some(before), true, None)
            .unwrap()
            .unwrap();
        assert!(
            left.contains("// my model") && left.contains("// mine") && !left.contains("tokwisp")
        );
        assert_eq!(read_json(&left), read_json(before));
    }

    #[test]
    fn empty_containers_of_the_user_are_not_ours() {
        for text in [
            "{\"mcpServers\": {}}",
            "{\"hooks\": {}}",
            "{\"hooks\": {\"PostToolUse\": []}}",
        ] {
            assert!(!want().present(text), "{text}");
            let after = want().apply(text).unwrap();
            assert!(want().present(&after));
            assert_eq!(
                read_json(
                    &want()
                        .remove(&after, Some(text), true, None)
                        .unwrap()
                        .unwrap()
                ),
                read_json(text)
            );
        }
    }

    #[test]
    fn upgrades_in_place_and_keeps_user_handlers() {
        let edit = want();
        let old = r#"{"hooks":{"PostToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"/old/tw hook claude post-tool-use"}]},{"matcher":"X","hooks":[{"type":"command","command":"mine"}]}],"Stop":[{"hooks":[{"type":"command","command":"/old/tw hook claude stop"},{"type":"command","command":"also mine"}]}]},"mcpServers":{"tokwisp":{"command":"/old/tw","args":["mcp"],"env":{"A":"1"}}}}"#;
        let v = read_json(&edit.apply(old).unwrap()).unwrap();
        assert_eq!(
            v["hooks"]["PostToolUse"][0]["hooks"][0]["command"],
            "/new/tokwisp hook claude post-tool-use"
        );
        assert_eq!(v["hooks"]["PostToolUse"][1]["hooks"][0]["command"], "mine");
        assert_eq!(
            v["hooks"]["Stop"],
            json!([{"hooks":[{"type":"command","command":"also mine"}]}])
        );
        assert_eq!(
            v["mcpServers"]["tokwisp"],
            json!({"command":"/new/tokwisp","args":["mcp"],"env":{"A":"1"}})
        );
    }

    #[test]
    fn refuses_what_it_cannot_edit() {
        let edit = want();
        for bad in [
            "{ model: 1 }",
            "[]",
            "{\"hooks\": []}",
            "{\"hooks\": {\"PostToolUse\": 1}}",
            "{\"a\": 1",
            r#"{"mcpServers":{"tokwisp":{"command":"other"}}}"#,
        ] {
            assert!(edit.apply(bad).is_err(), "{bad}");
        }
        assert!(Edit::Toml {
            command: "/x/tokwisp".into()
        }
        .apply("a = = 1")
        .is_err());
    }

    #[test]
    fn statusline_is_replaced_only_on_request_and_restored() {
        let before = r#"{"statusLine": {"type": "command", "command": "mine.sh", "padding": 1}}"#;
        assert_eq!(
            read_json(&want().apply(before).unwrap()).unwrap()["statusLine"]["command"],
            "mine.sh"
        );
        let edit = Edit::Json(Json {
            statusline: Statusline::Replace("/x/tw statusline".into()),
            ..Default::default()
        });
        let after = edit.apply(before).unwrap();
        assert_eq!(
            read_json(&after).unwrap()["statusLine"],
            json!({"type":"command","command":"/x/tw statusline","padding":1})
        );
        assert_eq!(
            edit.remove(&after, None, true, Some("mine.sh"))
                .unwrap()
                .unwrap(),
            before
        );
    }

    #[test]
    fn toml_round_trip() {
        let edit = Edit::Toml {
            command: "/x/tokwisp".into(),
        };
        for before in ["", "# top\nmodel = \"gpt\" # note\n\n[mcp_servers.other]\ncommand = \"o\"\n\n[hooks.state.\"/a:pre:0:0\"]\ntrusted_hash = \"x\"\n"] {
            let after = edit.apply(before).unwrap();
            assert!(after.contains("[mcp_servers.tokwisp]"), "{after}");
            assert_eq!(edit.apply(&after).unwrap(), after);
            assert_eq!(edit.remove(&after, Some(before), true, None).unwrap().unwrap(), before);
        }
    }

    #[test]
    fn windows_line_ends_and_byte_order_marks_stay() {
        let toml = Edit::Toml {
            command: "/x/tokwisp".into(),
        };
        for (edit, before) in [
            (&toml, "# top\r\nmodel = \"gpt\"\r\n\r\n[tui]\r\na = 1\r\n"),
            (&toml, "\u{feff}model = \"gpt\"\n"),
            (&want(), "\u{feff}{\r\n  \"model\": \"opus\"\r\n}\r\n"),
        ] {
            let after = edit.apply(before).unwrap();
            assert!(after.contains("tokwisp"), "{after:?}");
            assert_eq!(
                after.starts_with('\u{feff}'),
                before.starts_with('\u{feff}'),
                "{after:?}"
            );
            assert_eq!(
                after.matches('\n').count(),
                after
                    .matches(if before.contains('\r') { "\r\n" } else { "\n" })
                    .count(),
                "{after:?}"
            );
            assert_eq!(edit.apply(&after).unwrap(), after);
            assert_eq!(
                edit.remove(&after, Some(before), true, None)
                    .unwrap()
                    .unwrap(),
                before
            );
        }
        assert_eq!(read_json("\u{feff}{\"a\": 1}"), Some(json!({"a": 1})));
    }

    #[test]
    fn a_file_we_created_is_deleted_again() {
        let edit = Edit::Json(Json {
            versioned: true,
            hooks: vec![(
                "preToolUse",
                json!({"command": "/x/tw hook cursor pre-tool-use"}),
            )],
            ..Default::default()
        });
        let after = edit.apply("").unwrap();
        assert_eq!(edit.remove(&after, None, false, None).unwrap(), None);
        assert!(edit
            .remove(&after, Some("{}"), true, None)
            .unwrap()
            .is_some());
        let mine = r#"{"hooks": {"stop": [{"command": "mine"}]}}"#;
        let after = edit.apply(mine).unwrap();
        let left = edit
            .remove(&after, Some(mine), true, None)
            .unwrap()
            .unwrap();
        assert_eq!(
            read_json(&left),
            read_json(mine),
            "the version number was ours too"
        );
    }
}
