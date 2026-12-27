//! Splits text into roughly the pieces the o200k pre-tokenizer would see, without a regex engine.

/// Longest piece with its own table entry; longer ones scale linearly.
pub const MAX_LEN: usize = 24;

/// Word classes are `case * LEADS + lead`; the rest follow.
pub const LEADS: usize = 4;
const LOWER: usize = 0;
const CAPITAL: usize = 1;
const UPPER: usize = 2;
const MIXED: usize = 3;
/// Latin word with accented letters.
const ACCENTED: usize = 4;
const CYRILLIC: usize = 5;
const GREEK: usize = 6;
const ARABIC_HEBREW: usize = 7;
const FIRST_PLAIN: usize = 8 * LEADS;
pub const INDIC_THAI: usize = FIRST_PLAIN;
pub const HAN: usize = FIRST_PLAIN + 1;
pub const KANA: usize = FIRST_PLAIN + 2;
pub const HANGUL: usize = FIRST_PLAIN + 3;
pub const OTHER: usize = FIRST_PLAIN + 4;
/// ASCII punctuation: one repeated character, or a mix; `_NL` when line breaks are glued to it.
pub const RULE: usize = FIRST_PLAIN + 5;
pub const PUNCT: usize = FIRST_PLAIN + 6;
pub const PUNCT_NL: usize = FIRST_PLAIN + 7;
/// A run containing non-ASCII symbols: typographic quotes, box drawing, emoji.
pub const SYMBOL: usize = FIRST_PLAIN + 8;
pub const NEWLINE: usize = FIRST_PLAIN + 9;
pub const SPACE: usize = FIRST_PLAIN + 10;
pub const DIGITS: usize = FIRST_PLAIN + 11;
pub const CLASSES: usize = FIRST_PLAIN + 12;

// What stands directly before a word.
const NONE: usize = 0;
const BLANK: usize = 1;
const MARK: usize = 2;
const DIGIT: usize = 3;

const A_LOWER: u8 = 0;
const A_UPPER: u8 = 1;
const A_DIGIT: u8 = 2;
const A_SPACE: u8 = 3;
const A_PUNCT: u8 = 4;
const A_HIGH: u8 = 5;

const KIND: [u8; 256] = {
    let mut t = [A_PUNCT; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        t[i] = match b {
            b'a'..=b'z' => A_LOWER,
            b'A'..=b'Z' => A_UPPER,
            b'0'..=b'9' => A_DIGIT,
            b' ' | 9..=13 => A_SPACE,
            128.. => A_HIGH,
            _ => A_PUNCT,
        };
        i += 1;
    }
    t
};

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Latin,
    Word(usize),
    Run(usize),
    Symbol,
}

fn script(c: char) -> Script {
    match c as u32 {
        0xAA
        | 0xB5
        | 0xBA
        | 0xC0..=0xD6
        | 0xD8..=0xF6
        | 0xF8..=0x24F
        | 0x300..=0x36F
        | 0x1E00..=0x1EFF => Script::Latin,
        0x400..=0x52F => Script::Word(CYRILLIC),
        0x370..=0x3FF | 0x1F00..=0x1FFF => Script::Word(GREEK),
        0x590..=0x6FF | 0x750..=0x77F | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC => {
            Script::Word(ARABIC_HEBREW)
        }
        0x900..=0xEFF => Script::Run(INDIC_THAI),
        0x3400..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF => Script::Run(HAN),
        0x3041..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Script::Run(KANA),
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Script::Run(HANGUL),
        0x80..=0xBF
        | 0xD7
        | 0xF7
        | 0x2000..=0x2BFF
        | 0x3000..=0x3040
        | 0xE000..=0xF8FF
        | 0xFE00..=0xFE6F
        | 0xFF00..=0xFF65
        | 0xFFE0..=0xFFFF
        | 0x1F000..=0x1FFFF => Script::Symbol,
        _ => Script::Run(OTHER),
    }
}

/// Calls `emit(class, length, start, end)` for every piece, in order. Pieces cover the whole text.
#[inline(always)]
pub fn pieces(text: &str, mut emit: impl FnMut(usize, usize, usize, usize)) {
    let b = text.as_bytes();
    let n = b.len();
    let kind = |i: usize| if i < n { KIND[b[i] as usize] } else { A_SPACE };
    // Only called on a character boundary: every branch below consumes whole characters.
    let high = |i: usize| {
        let c = text[i..].chars().next().unwrap_or(' ');
        (script(c), c.len_utf8())
    };
    let mut i = 0;
    // Start of the piece in progress when a blank or mark was already consumed for it.
    let mut start = 0;
    let mut lead = NONE;
    while i < n {
        match kind(i) {
            A_LOWER | A_UPPER => {
                let from = i;
                while kind(i) == A_UPPER {
                    i += 1;
                }
                let uppers = i - from;
                while kind(i) == A_LOWER {
                    i += 1;
                }
                let mut len = i - from;
                let mut case = match (uppers, len - uppers) {
                    (0, _) => LOWER,
                    (_, 0) => UPPER,
                    (1, _) => CAPITAL,
                    _ => MIXED,
                };
                if kind(i) == A_HIGH && high(i).0 == Script::Latin {
                    (i, len) = latin(text, i, len);
                    case = ACCENTED;
                }
                emit(case * LEADS + lead, len, start, i);
                lead = NONE;
            }
            A_DIGIT => {
                if lead != NONE {
                    emit(SPACE, 1, start, i);
                    start = i;
                }
                while kind(i) == A_DIGIT {
                    i += 1;
                }
                emit(DIGITS, i - start, start, i);
                lead = DIGIT;
            }
            A_SPACE => {
                let mut last_break = None;
                while i < n && kind(i) == A_SPACE {
                    if b[i] == b'\n' || b[i] == b'\r' {
                        last_break = Some(i);
                    }
                    i += 1;
                }
                lead = NONE;
                if let Some(k) = last_break {
                    emit(NEWLINE, k + 1 - start, start, k + 1);
                    start = k + 1;
                }
                if i == n {
                    if i > start {
                        emit(SPACE, i - start, start, i);
                    }
                } else if i > start {
                    if i - start > 1 {
                        emit(SPACE, i - 1 - start, start, i - 1);
                        start = i - 1;
                    }
                    lead = if b[i - 1] == b' ' { BLANK } else { MARK };
                    continue;
                }
            }
            A_PUNCT => {
                // A single mark sticks to the word after it: ".foo", "(bar", "_baz".
                if lead == NONE || lead == DIGIT {
                    let next = kind(i + 1);
                    if next <= A_UPPER
                        || (next == A_HIGH && !matches!(high(i + 1).0, Script::Symbol))
                    {
                        i += 1;
                        lead = MARK;
                        continue;
                    }
                }
                i = marks(text, i, start, &mut emit);
                lead = NONE;
            }
            _ => match high(i) {
                (Script::Latin, _) => {
                    let (end, len) = latin(text, i, 0);
                    i = end;
                    emit(ACCENTED * LEADS + lead, len, start, i);
                    lead = NONE;
                }
                (Script::Symbol, _) => {
                    i = marks(text, i, start, &mut emit);
                    lead = NONE;
                }
                (s, _) => {
                    let mut len = 0;
                    while kind(i) == A_HIGH {
                        let (t, w) = high(i);
                        if t != s {
                            break;
                        }
                        i += w;
                        len += 1;
                    }
                    let class = match s {
                        Script::Word(c) => c * LEADS + lead,
                        Script::Run(c) => c,
                        _ => OTHER,
                    };
                    emit(class, len, start, i);
                    lead = NONE;
                }
            },
        }
        start = i;
    }
}

/// Extends a Latin word that contains accented letters.
fn latin(text: &str, mut i: usize, mut len: usize) -> (usize, usize) {
    for c in text[i..].chars() {
        if !(c.is_ascii_alphabetic() || (!c.is_ascii() && script(c) == Script::Latin)) {
            break;
        }
        i += c.len_utf8();
        len += 1;
    }
    (i, len)
}

/// A run of punctuation and symbols, plus the line breaks glued to its end.
#[inline(always)]
fn marks(
    text: &str,
    from: usize,
    start: usize,
    emit: &mut impl FnMut(usize, usize, usize, usize),
) -> usize {
    let b = text.as_bytes();
    let (mut i, mut len, mut same, mut ascii) = (from, 0, true, true);
    let first = text[i..].chars().next();
    while i < b.len() {
        match KIND[b[i] as usize] {
            A_PUNCT => {
                same &= b[i] == b[from];
                i += 1;
            }
            A_HIGH => {
                let c = text[i..].chars().next().unwrap_or(' ');
                if script(c) != Script::Symbol {
                    break;
                }
                same &= Some(c) == first;
                ascii = false;
                i += c.len_utf8();
            }
            _ => break,
        }
        len += 1;
    }
    let run = i;
    while i < b.len() && (b[i] == b'\n' || b[i] == b'\r') {
        i += 1;
    }
    let class = if same && len > 3 {
        RULE
    } else if !ascii {
        SYMBOL
    } else if i > run {
        PUNCT_NL
    } else {
        PUNCT
    };
    emit(class, len, start, i);
    i
}
