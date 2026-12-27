//! Finds credentials by their published formats, plus values assigned to names such as PASSWORD.
//! There is no entropy guess, so commit hashes, checksums and ids stay readable.
use regex::{Captures, Regex};
use std::ops::Range;
use std::sync::LazyLock;

struct Rule {
    /// The rule runs only if the text contains one of these. Compiling a regex costs more than
    /// searching, and most outputs hold no credential at all.
    hints: &'static [&'static str],
    regex: LazyLock<Regex>,
    replacement: &'static str,
}

macro_rules! rule {
    ($hints:expr, $regex:expr, $replacement:expr) => {
        Rule {
            hints: &$hints,
            regex: LazyLock::new(|| {
                // ASCII word boundaries keep the fast engine on text with other scripts.
                Regex::new(&$regex.replace(r"\b", r"(?-u:\b)")).expect("tested pattern")
            }),
            replacement: $replacement,
        }
    };
}

static RULES: [Rule; 17] = [
    // A whole block with key material, also when quoted, numbered or prefixed by grep or diff...
    rule!(
        ["PRIVATE KEY"],
        r#"-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----[A-Za-z0-9+/=\s\\:,."'|>_→()-]*?[A-Za-z0-9+/=]{24}[A-Za-z0-9+/=\s\\:,."'|>_→()-]*?-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----"#,
        "[redacted:private-key]"
    ),
    // ...or one that was cut off before its end.
    rule!(
        ["PRIVATE KEY"],
        r#"-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----(?:\s*[A-Z][A-Za-z-]+: [^\n]*)*(?:(?:\\[rn]|[\s0-9|>→:"'+])*[A-Za-z0-9+/=]{24,})+"#,
        "[redacted:private-key]"
    ),
    rule!(
        ["AKIA", "ASIA"],
        r"\b(?:AKIA|ASIA)[A-Z2-7]{16}\b",
        "[redacted:aws-key]"
    ),
    rule!(
        ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"],
        r"\b(?:gh[pousr]_[A-Za-z0-9_]{36,}|github_pat_[A-Za-z0-9_]{60,})",
        "[redacted:github-token]"
    ),
    rule!(
        ["glpat-"],
        r"\bglpat-[A-Za-z0-9_-]{20,}",
        "[redacted:gitlab-token]"
    ),
    rule!(["npm_"], r"\bnpm_[A-Za-z0-9]{36}\b", "[redacted:npm-token]"),
    rule!(
        ["sk-ant-"],
        r"\bsk-ant-[A-Za-z0-9_-]{20,}",
        "[redacted:anthropic-key]"
    ),
    rule!(
        ["sk-or-"],
        r"\bsk-or-v1-[A-Za-z0-9]{32,}",
        "[redacted:openrouter-key]"
    ),
    rule!(
        ["sk-"],
        r"\bsk-(?:(?:proj|svcacct|admin)-[A-Za-z0-9_-]{20,}|[A-Za-z0-9]{32,})",
        "[redacted:openai-key]"
    ),
    rule!(
        ["AIza"],
        r"\bAIza[A-Za-z0-9_-]{35}",
        "[redacted:google-key]"
    ),
    rule!(
        ["ya29.", "GOCSPX-"],
        r"\b(?:ya29\.|GOCSPX-)[A-Za-z0-9_-]{20,}",
        "[redacted:google-token]"
    ),
    rule!(
        ["xox", "xapp-"],
        r"\b(?:xox[a-z]|xapp)-[A-Za-z0-9-]{10,}",
        "[redacted:slack-token]"
    ),
    rule!(
        ["hooks.slack.com/"],
        r"hooks\.slack\.com/(?:services|workflows)/[A-Za-z0-9/_-]{20,}",
        "hooks.slack.com/[redacted:slack-webhook]"
    ),
    rule!(
        ["sk_live_", "sk_test_", "rk_live_", "rk_test_", "whsec_"],
        r"\b(?:[sr]k_(?:live|test)_[A-Za-z0-9]{16,}|whsec_[A-Za-z0-9+/=]{24,})",
        "[redacted:stripe-key]"
    ),
    rule!(
        ["eyJ"],
        r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*",
        "[redacted:jwt]"
    ),
    // Placeholders such as ${DB_PASS}, <password> and *** are left alone.
    rule!(
        ["://"],
        r#"\b([A-Za-z][A-Za-z0-9+.-]*://[^\s/:@"'<>]*:)(?:[^\s/@"'<>$\{%*]|%[0-9A-Fa-f]{2})[^\s/@"'<>]*(?:@[^\s/@"'<>?#,:]*)*@"#,
        "$1[redacted:password]@"
    ),
    rule!(
        ["Bearer ", "bearer ", "Authorization", "authorization"],
        r#"\b((?i-u:bearer|authorization["']?\s*[:=]\s*["']?(?:basic|token))\s+)[A-Za-z0-9._~+/-]{16,}=*"#,
        "$1[redacted:token]"
    ),
];

static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"((?i-u:passw(?:or)?d|passphrase|pwd|(?:db|user|admin|root|smtp|mail)_?pass|secret|token|credential|(?:api|access|private|auth|account|signing|encryption)[_-]?key|(?-i:_PASS|_KEY))[A-Za-z0-9_-]*)",
        r#"(\\?["']?[ \t]{0,3}(?::|=>?)[ \t]{0,3})"#,
        r#"(\\"[^"\\\n]*\\"|"(?:[^"\\\n]|\\.)*"|'[^'\n]*'|[^\s"'`,;&<>()\[\]{}|]+)"#,
    ))
    .expect("tested pattern")
});

/// Replaces credentials (API keys, tokens, private keys, passwords in URLs, .env style secrets) with [redacted:<type>].
pub fn redact(text: &str) -> String {
    let mut known = std::borrow::Cow::Borrowed(text);
    for rule in &RULES {
        if rule.hints.iter().any(|h| known.contains(h)) {
            if let std::borrow::Cow::Owned(s) = rule.regex.replace_all(&known, rule.replacement) {
                known = s.into();
            }
        }
    }
    let mut out = String::with_capacity(known.len());
    let (mut copied, mut at) = (0, 0);
    while let Some(c) = ASSIGNMENT.captures_at(&known, at) {
        let (all, raw) = (c.get_match(), c.get(3).map_or(0..0, |m| m.range()));
        at = match assignment(&known, &c) {
            Some((kind, secret)) => {
                out.push_str(&known[copied..secret.start]);
                out.push_str("[redacted:");
                out.push_str(kind);
                out.push(']');
                copied = secret.end;
                secret.end
            }
            // The value may hold an assignment of its own: config::token::password=...
            // The limit keeps one endless line from being searched again and again.
            None if raw.len() <= 128 => raw.start,
            None => all.end(),
        };
    }
    out.push_str(&known[copied..]);
    out
}

/// Kind and position of the credential, or None for ordinary text.
fn assignment(text: &str, c: &Captures) -> Option<(&'static str, Range<usize>)> {
    let (name, sep, raw) = (&c[1], &c[2], &c[3]);
    let all = c.get_match();
    let quote = ["\\\"", "\"", "'"]
        .into_iter()
        .find(|q| raw.starts_with(q))
        .map_or(0, str::len);
    let mut secret = all.end() - raw.len() + quote..all.end() - quote;
    let before = text[..all.start()]
        .rfind(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')))
        .map_or(0, |i| {
            i + text[i..].chars().next().map_or(1, char::len_utf8)
        });
    let key = &text[before..all.end() - raw.len() - sep.len()];
    let first = matches!(text[..before].bytes().last(), None | Some(b'\n'));
    let env = sep == "=" && !key.contains(|ch: char| ch.is_ascii_lowercase());
    // In a .env file the value ends with the line, whatever marks it contains.
    if env && quote == 0 && (first || text[..before].ends_with("export ")) {
        secret.end += text[secret.end..]
            .find(char::is_whitespace)
            .unwrap_or(text.len() - secret.end);
    }
    let next = text[secret.end..].bytes().next().unwrap_or(b'\n');
    let line = Line {
        env,
        whole: sep == "=" && first && matches!(next, b'\n' | b'\r'),
        any_key: name.starts_with("_KEY"),
        any_pass: name.eq("_PASS"),
        // A module path: `token::parse`.
        path: sep == ":" && raw.starts_with(':'),
        next,
    };
    let kind = secret_kind(key, &text[secret.clone()], quote > 0, &line)?;
    Some((kind, secret))
}

struct Line {
    /// UPPER_CASE=value, the form of .env files and shell commands.
    env: bool,
    /// key=value fills the line, the form of .properties files.
    whole: bool,
    /// Some other ..._KEY, which may as well be a cache or primary key.
    any_key: bool,
    /// Some other ..._PASS, which outside of KEY=value is mostly a step, not a password.
    any_pass: bool,
    path: bool,
    next: u8,
}

/// ${VAR}, {{ var }}, <password>, ***, %s, %VAR%, and in code *pointer or &reference.
fn placeholder(value: &str, env: bool) -> bool {
    value.starts_with(['$', '{', '<'])
        || value.bytes().all(|b| b == b'*')
        || ["%s", "%("].iter().any(|p| value.starts_with(p))
        || (value.starts_with('%') && value.ends_with('%'))
        || (!env && value.starts_with(['%', '*', '&']))
}

/// Decides whether an assigned value is a credential or ordinary code.
fn secret_kind(key: &str, value: &str, quoted: bool, line: &Line) -> Option<&'static str> {
    let key = key.to_ascii_lowercase();
    let ends = |words: &[&str]| words.iter().any(|w| key.ends_with(w));
    let password = ends(&["password", "passwd", "pwd", "passphrase", "pass"]);
    let secret = !line.any_key
        && ends(&[
            "secret",
            "token",
            "credential",
            "credentials",
            "key",
            "key_base",
        ]);
    let lower = value.to_ascii_lowercase();
    if value.is_empty()
        // A sentence, unless it is the passphrase of a .env file.
        || (value.contains(char::is_whitespace) && !(password && quoted && line.env))
        || value.contains("[redacted")
        || placeholder(value, line.env)
        || line.path
        || [
            "true",
            "false",
            "null",
            "none",
            "nil",
            "undefined",
            "string",
            "required",
            "optional",
            "password",
            "secret",
            "token",
        ]
        .contains(&lower.as_str())
        || (!quoted && matches!(line.next, b'(' | b'[' | b'{' | b'<'))
    {
        return None;
    }
    let digit = value.contains(|c: char| c.is_ascii_digit());
    let letter = value.contains(|c: char| c.is_ascii_alphabetic());
    if password {
        // The shell's working directory, counters such as TESTS_PASS=12, and constants.
        if (matches!(key.as_str(), "pwd" | "oldpwd") && value.contains(['/', '\\']))
            || (key.ends_with("_pass") && value.len() < 6 && !letter)
            || (line.any_pass && !line.env)
        {
            return None;
        }
        let clear = quoted && value.len() >= 4
            || line.env
            || line.whole
            || (value.len() >= 6 && digit && !names(value, 2));
        return clear.then_some("password");
    }
    // A version range, a path or a link next to a package or field called "...token".
    let harmless = value
        .trim_start_matches(['^', '~', '>', '=', 'v'])
        .split('.')
        .take(2)
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && value.contains('.')
        || ["./", "../", "~/", "http://", "https://", "file:"]
            .iter()
            .any(|p| value.starts_with(p))
        || (value.starts_with('/') && value == lower)
        || (!quoted && !line.env && type_name(value));
    if harmless {
        return None;
    }
    let strong = value.len() >= 8 && letter && digit;
    let clear = if secret {
        line.env && letter
            || line.whole && letter
            || quoted && (strong || value.len() >= 16) && !names(value, 1)
            || !quoted && strong && !names(value, if value.len() >= 16 { 2 } else { 1 })
    } else {
        // GITHUB_TOKEN_CI=... and MASTER_KEY=..., but not MAX_TOKENS=4096 or TOKEN_TYPE=bearer.
        line.env && strong && !names(value, 1) && !ends(&["cache_key", "public_key"])
    };
    clear.then_some("secret")
}

/// Uint8Array, Base64String, Ed25519PrivateKey: capitalised words around a single number.
fn type_name(value: &str) -> bool {
    let words = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_uppercase())
            && s.bytes().all(|b| b.is_ascii_alphabetic())
            && !s
                .as_bytes()
                .windows(2)
                .any(|w| w.iter().all(u8::is_ascii_uppercase))
    };
    let Some(at) = value.find(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    let tail = value[at..].trim_start_matches(|c: char| c.is_ascii_digit());
    value.len() - at - tail.len() <= 5 && words(&value[..at]) && words(tail)
}

/// Looks like `at_least` or more words joined as in code: next_token2, Token::Sha256, my-secret-name.
fn names(value: &str, at_least: usize) -> bool {
    let mut parts = 0;
    value
        .split(['.', '_', '-', ':'])
        .filter(|p| !p.is_empty())
        .all(|p| {
            parts += 1;
            let word = p.trim_end_matches(|c: char| c.is_ascii_digit());
            (!word.is_empty() || parts > 1)
                && p.len() - word.len() <= 3
                && word.bytes().all(|b| b.is_ascii_alphabetic())
        })
        && parts >= at_least
}

#[cfg(test)]
mod tests {
    use super::redact;

    // Assembled at run time, so secret scanners do not flag this file.
    fn fake(prefix: &str, n: usize) -> String {
        prefix
            .chars()
            .chain("aB3dE5fG7hJ9kL2mN4pQ6rS8tU0vW1xY".chars().cycle().take(n))
            .collect()
    }

    #[test]
    fn known_formats() {
        let aws = format!("AKIA{}", "ABCDEFGH234567AB");
        let jwt = format!("{}.{}.{}", fake("eyJ", 20), fake("eyJ", 40), fake("", 43));
        let cases = [
            (aws, "aws-key"),
            (fake("ghp_", 36), "github-token"),
            (fake("github_pat_", 82), "github-token"),
            (fake("glpat-", 20), "gitlab-token"),
            (fake("npm_", 36), "npm-token"),
            (fake("sk-ant-api03-", 90), "anthropic-key"),
            (fake("sk-proj-", 48), "openai-key"),
            (fake("sk-", 48), "openai-key"),
            (fake("sk-or-v1-", 64), "openrouter-key"),
            (fake("AIza", 35), "google-key"),
            (fake("ya29.", 60), "google-token"),
            (fake("xoxb-", 40), "slack-token"),
            (fake("sk_live_", 24), "stripe-key"),
            (fake("whsec_", 32), "stripe-key"),
            (jwt, "jwt"),
        ];
        for (secret, kind) in cases {
            for text in [
                format!("got {secret} here"),
                format!("\"{secret}\""),
                format!("x={secret}\n"),
                format!("ключ {secret}."),
            ] {
                let out = redact(&text);
                assert_eq!(
                    out,
                    text.replace(&secret, &format!("[redacted:{kind}]")),
                    "{kind}"
                );
                assert_eq!(redact(&out), out, "second pass changes nothing");
            }
        }
        let hook = format!(
            "https://hooks.slack.com/services/T000/B000/{}",
            fake("", 24)
        );
        assert_eq!(
            redact(&hook),
            "https://hooks.slack.com/[redacted:slack-webhook]"
        );
        assert_eq!(
            redact(&format!("Authorization: Bearer {}", fake("", 30))),
            "Authorization: Bearer [redacted:token]"
        );
        assert_eq!(
            redact(&format!("-H 'authorization: Basic {}='", fake("", 30))),
            "-H 'authorization: Basic [redacted:token]'"
        );
    }

    #[test]
    fn private_keys() {
        let line = fake("", 64);
        let (begin, end) = (
            "-----BEGIN RSA PRIVATE KEY-----",
            "-----END RSA PRIVATE KEY-----",
        );
        let pem = format!("a\n{begin}\nProc-Type: 4,ENCRYPTED\n\n{line}\n{line}\nabc=\n{end}\nb");
        assert_eq!(redact(&pem), "a\n[redacted:private-key]\nb");
        let json = format!("{{\"key\": \"{begin}\\n{line}\\nabc=\\n{end}\\n\"}}");
        assert_eq!(redact(&json), "{\"key\": \"[redacted:private-key]\\n\"}");
        let numbered = format!("  1→{begin}\n  2→{line}\n  3→{end}\n");
        assert_eq!(redact(&numbered), "  1→[redacted:private-key]\n");
        let cut = redact(&format!("{begin}\n{line}\n{line}\n\n[3 lines left out]"));
        assert!(
            !cut.contains(&line) && cut.ends_with("[3 lines left out]"),
            "{cut}"
        );
        let pgp = format!("-----BEGIN PGP PRIVATE KEY BLOCK-----\nVersion: GnuPG v2 (GNU/Linux)\n\n{line}\n=abcd\n-----END PGP PRIVATE KEY BLOCK-----");
        assert_eq!(redact(&pgp), "[redacted:private-key]");
        let cut = redact(&format!("{begin}\nProc-Type: 4,ENCRYPTED\n\n{line}\n"));
        assert_eq!(cut, "[redacted:private-key]\n");
        for code in [
            format!("BEGIN = \"{begin}\"\nEND = \"{end}\""),
            format!("if s.starts_with(\"{begin}\") {{ return parse(s); }}"),
            format!("{begin}\nis how a key file starts"),
        ] {
            assert_eq!(redact(&code), code);
        }
    }

    #[test]
    fn assignments_and_urls() {
        for (text, want) in [
            ("DB_PASSWORD=hunter2", "DB_PASSWORD=[redacted:password]"),
            (
                "export API_KEY=\"abc123def456\"",
                "export API_KEY=\"[redacted:secret]\"",
            ),
            (
                "docker run -e DB_PASSWORD=pw -e PORT=80",
                "docker run -e DB_PASSWORD=[redacted:password] -e PORT=80",
            ),
            (
                "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
                "AWS_SECRET_ACCESS_KEY=[redacted:secret]",
            ),
            (
                "aws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
                "aws_secret_access_key = [redacted:secret]",
            ),
            (
                "SECRET_KEY_BASE=abcdefabcdef",
                "SECRET_KEY_BASE=[redacted:secret]",
            ),
            (
                "GITHUB_TOKEN_CI=a8f7d6a8f7d6",
                "GITHUB_TOKEN_CI=[redacted:secret]",
            ),
            (
                "spring.datasource.password=correcthorse\n",
                "spring.datasource.password=[redacted:password]\n",
            ),
            (
                "{\"password\": \"hunter2\", \"user\": \"bob\"}",
                "{\"password\": \"[redacted:password]\", \"user\": \"bob\"}",
            ),
            ("password: hunter22", "password: [redacted:password]"),
            (
                "clientSecret: 'q8Zk2Lm9xW'",
                "clientSecret: '[redacted:secret]'",
            ),
            (
                // Split so that secret scanners do not take this made-up value for a real token.
                concat!(
                    "//registry.npmjs.org/:_auth",
                    "Token=8d1f3b5a-11aa-4bbb-9ccc-0123456789ab"
                ),
                "//registry.npmjs.org/:_authToken=[redacted:secret]",
            ),
            (
                "postgres://app:s3cret@db:5432/x",
                "postgres://app:[redacted:password]@db:5432/x",
            ),
            (
                "redis://:s3cret@cache/0",
                "redis://:[redacted:password]@cache/0",
            ),
            (
                "postgres://u:%40bc123@h/db",
                "postgres://u:[redacted:password]@h/db",
            ),
            (
                "postgres://u:p@ss1@h/db",
                "postgres://u:[redacted:password]@h/db",
            ),
            ("DB_PASS=hunter2", "DB_PASS=[redacted:password]"),
            ("smtp_pass: 'hunter2'", "smtp_pass: '[redacted:password]'"),
            (
                "PASSPHRASE=\"correct horse battery staple\"",
                "PASSPHRASE=\"[redacted:password]\"",
            ),
            (
                "RAILS_MASTER_KEY=0123456789abcdef0123456789abcdef",
                "RAILS_MASTER_KEY=[redacted:secret]",
            ),
            ("DB_PASSWORD=*abc123x", "DB_PASSWORD=[redacted:password]"),
            (
                "A=1\nexport DB_PASSWORD=pa&s,s;12\nB=2",
                "A=1\nexport DB_PASSWORD=[redacted:password]\nB=2",
            ),
            (
                r#"{\"password\": \"hunter2\", \"n\": 1}"#,
                r#"{\"password\": \"[redacted:password]\", \"n\": 1}"#,
            ),
            (r#"TOKEN="abc\"def123ghi""#, r#"TOKEN="[redacted:secret]""#),
            (
                "config::token::password=hunter2",
                "config::token::password=[redacted:password]",
            ),
        ] {
            assert_eq!(redact(text), want);
            assert_eq!(redact(want), want, "second pass changes nothing");
        }
    }

    #[test]
    fn normal_text_survives() {
        for text in [
            "commit 3f786850e387550fdab836ed7e6dc881de23001b",
            "index 83db48f..bf269f4 100644",
            "\"integrity\": \"sha512-v2kDEe57lecTulaDIuNTPy3Ry4gLGJ6Z1O3vE1krgXZNrsQ+LFTGHVxVjcXPs17LhbZVGedAJv8XZ1tvj5FvSg==\"",
            "MAX_TOKENS=4096",
            "let max_tokens: usize = 4096;",
            "\"original_tokens\": 120400,",
            "TOKEN_TYPE=bearer",
            "PASSWORD_MIN_LENGTH=12",
            "API_KEY_FILE=/run/secrets/api_key",
            "const token = await getToken();",
            "token = parser.next_token2()",
            "let token = tokens[0];",
            "token: Token::Sha256,",
            "password: String,",
            "password: string;",
            "def login(user, password=None):",
            "login(user=user, password=password)",
            "password = os.environ[\"DB_PASSWORD\"]",
            "PASSWORD=$DB_PASSWORD",
            "TOKEN=\"${{ secrets.GITHUB_TOKEN }}\"",
            "\"js-tokens\": \"^9.0.0\",",
            "\"jsonwebtoken\": \"^10.12.13\",",
            "<label>Password: </label>",
            "token: \"identifier\"",
            "secretName: \"my-app-secret-name\"",
            "import token from './token2.module.js'",
            "postgres://user:${DB_PASS}@host/db",
            "https://example.com:8080/path?x=1",
            "http://localhost:3000/@scope/pkg",
            "class=\"sk-loading-indicator-wrapper-large\"",
            "task-force-of-the-northern-regions",
            "error[E0308]: mismatched types --> src/token.rs:12:5",
            "assertion failed: secret_key == expected",
            "Basic authentication is required for this endpoint",
            "пароль: не указан",
            "PWD=/Users/bob/project1",
            "OLDPWD=C:\\work\\p1",
            "test token::parse_2 ... ok",
            "test tests::api_key::test_3_keys ... ok",
            "secret: Uint8Array,",
            "private_key: Ed25519PrivateKey",
            "token: Base64String;",
            "apiKey: process.env.API_KEY_2,",
            "PRIMARY_KEY=id",
            "CACHE_KEY=linux-3f786850e387",
            "TESTS_PASS=12",
            "pub const DEFRAG_PASS: D3D12_PASS_FLAGS = X(4i32);",
            "SSH_PRIVATE_KEY=~/.ssh/id_ed25519",
            "postgres://u:%s@h/db",
            "PASSWORD=********",
        ] {
            assert_eq!(redact(text), text);
        }
        // Real code: this crate.
        for code in [
            include_str!("lib.rs"),
            include_str!("db.rs"),
            include_str!("analytics.rs"),
            include_str!("pricing.rs"),
        ] {
            assert_eq!(redact(code), code);
        }
    }
}
