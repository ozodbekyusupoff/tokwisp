//! Token counting. `Exact` only where a public tokenizer exists for the model.
use serde::{Deserialize, Serialize};

#[doc(hidden)]
pub mod pieces;
mod table;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Exact,
    Estimate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub tokens: usize,
    pub method: Method,
}

/// Fast allocation-free estimate; used in every hot path and in the browser.
///
/// It cuts the text where the o200k pre-tokenizer would and adds up the average cost of each piece
/// from a table fitted with `examples/calibrate.rs`. Error against exact o200k_base on files that
/// were not used for fitting (total over the file, then mean absolute error per 4 KB block):
///
/// | text | total | per block | | text | total | per block |
/// |---|---|---|---|---|---|---|
/// | Rust | +4.6% | 5.4% | | system log | -0.7% | 1.1% |
/// | Python | +4.7% | 5.6% | | `ls -l` | -0.5% | 4.9% |
/// | TypeScript | +3.3% | 5.2% | | `grep -n` | +7.8% | 7.8% |
/// | JavaScript | -2.5% | 8.0% | | JSON | +0.9% | 2.7% |
/// | minified JS | +5.6% | 6.1% | | lock files | +1.5% | 1.5% |
/// | C headers | +8.0% | 8.4% | | Markdown | +2.5% | 3.5% |
/// | English | +3.3% | 5.6% | | Chinese | +0.4% | 7.0% |
/// | Russian | +9.9% | 12.1% | | Japanese | -2.1% | 4.3% |
/// | Ukrainian | -11.6% | 11.1% | | Korean | -2.9% | 3.9% |
/// | German | -13.8% | 13.5% | | French | -1.5% | 3.2% |
///
/// Speed: 1 MB of Rust in 2.6 ms on an Apple M3 Pro. Claude and Gemini use tokenizers that
/// are not public, so for them the distance to the billed count is unknown.
pub fn estimate(text: &str) -> usize {
    let mut milli = 0u64;
    pieces::pieces(text, |class, len, _, _| {
        milli += if class == pieces::DIGITS {
            // o200k splits digits in threes and every group is one token.
            len.div_ceil(3) as u64 * 1000
        } else if len <= pieces::MAX_LEN {
            table::TABLE[class][len] as u64
        } else {
            table::TABLE[class][pieces::MAX_LEN] as u64 * len as u64 / pieces::MAX_LEN as u64
        };
    });
    (milli.div_ceil(1000)) as usize
}

/// Exact for models with a public encoding (feature `exact`), estimate otherwise. Text with more
/// than 100 KB of blanks in a row is estimated too, because the exact tokenizer cannot take it.
///
/// The first exact call in a process loads the vocabulary, about 50 ms; short-lived hooks should
/// use [`estimate`]. Measured choice, release build with both encodings: tiktoken-rs 0.12.1 loads
/// o200k in 48 ms and makes a 7 MB binary, bpe-openai 0.3.3 loads it in 29 ms but makes a 49 MB one.
pub fn count(text: &str, model: Option<&str>) -> Count {
    #[cfg(feature = "exact")]
    if let Some(encoding) = model.and_then(encoding).filter(|_| !long_blank(text)) {
        let tokenizer = match encoding {
            Encoding::O200k => tiktoken_rs::o200k_base_singleton(),
            Encoding::Cl100k => tiktoken_rs::cl100k_base_singleton(),
        };
        return Count {
            tokens: tokenizer.encode_ordinary(text).len(),
            method: Method::Exact,
        };
    }
    #[cfg(not(feature = "exact"))]
    let _ = model;
    Count {
        tokens: estimate(text),
        method: Method::Estimate,
    }
}

/// tiktoken-rs panics when its regex engine runs out of stack on a very long run of blanks.
#[cfg(feature = "exact")]
fn long_blank(text: &str) -> bool {
    text.split(|c: char| !c.is_whitespace())
        .any(|run| run.len() > 100_000)
}

#[cfg(feature = "exact")]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Encoding {
    O200k,
    Cl100k,
}

/// The mapping OpenAI publishes in tiktoken's model.py. Models it does not list (GPT-6 as of
/// 2026-12-27) have no confirmed encoding, so they stay estimates.
#[cfg(feature = "exact")]
fn encoding(model: &str) -> Option<Encoding> {
    let model = model.strip_prefix("openai/").unwrap_or(model);
    // A family matches its bare name and its dated or suffixed variants, never a longer number.
    let is = |family: &&str| {
        model
            .strip_prefix(*family)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '.', ':']))
    };
    if [
        "gpt-5",
        "gpt-4o",
        "chatgpt-4o",
        "gpt-4.1",
        "gpt-4.5",
        "gpt-oss",
        "o1",
        "o3",
        "o4-mini",
    ]
    .iter()
    .any(is)
    {
        Some(Encoding::O200k)
    } else if model == "gpt-4"
        || model.starts_with("gpt-4-")
        || [
            "gpt-3.5",
            "gpt-3.5-turbo",
            "gpt-35-turbo",
            "text-embedding-3",
            "text-embedding-ada-002",
        ]
        .iter()
        .any(is)
    {
        Some(Encoding::Cl100k)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_edges() {
        assert_eq!(estimate(""), 0);
        for t in [
            "a",
            " ",
            "\n",
            "7",
            ".",
            "é",
            "漢",
            "\u{1f980}",
            "\u{0}",
            "ё",
        ] {
            assert!((1..=4).contains(&estimate(t)), "{t:?}: {}", estimate(t));
        }
        assert_eq!(estimate("1234567"), 3);
        // Longer text never costs less.
        let line = "    let total = items.iter().map(|x| x.price).sum::<f64>();\n";
        assert!(estimate(&line.repeat(100)) > 90 * estimate(line));
    }

    #[test]
    fn pieces_cover_everything_once() {
        let text = " \t\nfoo.barBaz(HTTPServer) 12ab  \u{2014}\u{4f60}\u{597d}, \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{7}caf\u{e9}s \u{1f980}\r\n\r\n  \u{e44}\u{3042} -> ----- .\u{e9}t\u{e9} (\u{2014} 5";
        let mut at = 0;
        pieces::pieces(text, |class, len, a, b| {
            assert!(class < pieces::CLASSES && len > 0 && b > a);
            assert_eq!(a, at);
            assert!(text.is_char_boundary(a));
            at = b;
        });
        assert_eq!(at, text.len());
    }

    #[cfg(feature = "exact")]
    mod exact {
        use super::super::*;

        #[test]
        fn models_with_a_public_encoding_are_exact() {
            for m in [
                "gpt-5",
                "gpt-5.5",
                "gpt-5.4-mini",
                "openai/gpt-5.2",
                "gpt-4o-2024-05-13",
                "o3",
                "o4-mini",
                "gpt-4.1-nano",
            ] {
                assert_eq!(encoding(m), Some(Encoding::O200k), "{m}");
            }
            for m in [
                "gpt-4",
                "gpt-4-turbo",
                "gpt-4-32k",
                "gpt-3.5-turbo-0301",
                "text-embedding-3-small",
            ] {
                assert_eq!(encoding(m), Some(Encoding::Cl100k), "{m}");
            }
            for m in [
                "gpt-6.2-sol",
                "gpt-50",
                "claude-opus-5-6",
                "gemini-4-neon",
                "o30",
                "",
                "gpt",
            ] {
                assert_eq!(encoding(m), None, "{m}");
            }
        }

        #[test]
        fn exact_counts() {
            // Reference values from OpenAI's tiktoken.
            let c = count("hello world", Some("gpt-5"));
            assert_eq!((c.tokens, c.method), (2, Method::Exact));
            assert_eq!(
                count("antidisestablishmentarianism", Some("gpt-4o")).tokens,
                6
            );
            assert_eq!(
                count("antidisestablishmentarianism", Some("gpt-4")).tokens,
                6
            );
            assert_eq!(
                count("hello world", Some("claude-opus-5-6")).method,
                Method::Estimate
            );
            assert_eq!(count("hello world", None).method, Method::Estimate);
        }

        #[test]
        fn endless_blanks_do_not_panic() {
            for (n, method) in [(100_000, Method::Exact), (2_000_000, Method::Estimate)] {
                for blank in [" ", "\t", "\n"] {
                    let text = format!("a{}b", blank.repeat(n));
                    assert_eq!(count(&text, Some("gpt-5")).method, method, "{n} {blank:?}");
                }
            }
        }

        #[test]
        fn estimate_stays_close_to_o200k() {
            let samples = [
                ("rust", include_str!("lib.rs"), 12.0),
                ("rust 2", include_str!("pieces.rs"), 12.0),
                ("toml", include_str!("../Cargo.toml"), 15.0),
                ("russian", "Каждый запрос отправляет всю историю разговора заново, поэтому длинный вывод команд быстро съедает контекст. Программа сохраняет оригинал на диске и передаёт модели только важные строки.", 25.0),
                ("chinese", "每次请求都会重新发送整个对话，因此冗长的命令输出会很快占满上下文。该程序把原文保存在本地磁盘上，只把重要的内容传给模型。", 25.0),
            ];
            for (name, text, limit) in samples {
                let exact = count(text, Some("gpt-5")).tokens as f64;
                let error = (estimate(text) as f64 / exact - 1.0) * 100.0;
                assert!(error.abs() < limit, "{name}: {error:+.1}%");
            }
        }
    }
}
