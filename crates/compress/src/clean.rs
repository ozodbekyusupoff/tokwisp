//! Lossless normalisation: what a terminal would have shown, without the control codes.
use crate::signal;
use std::borrow::Cow;

pub fn clean(text: &str) -> Cow<'_, str> {
    if !text
        .bytes()
        .any(|b| matches!(b, 0x1b | b'\r' | 0x08 | 0x07))
        && !text.contains('\u{9b}')
    {
        return Cow::Borrowed(text);
    }
    // In a diff a carriage return can be the whole change.
    let keep_cr = text.contains("@@ -");
    let plain = strip_codes(text);
    if !plain.contains('\r') {
        return Cow::Owned(plain);
    }
    let mut out = String::with_capacity(plain.len());
    for (n, line) in plain.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let body = line.trim_end_matches('\r');
        if keep_cr {
            out.push_str(line);
        } else if body.contains('\r') {
            frames(body, &mut out);
        } else {
            out.push_str(body);
        }
    }
    Cow::Owned(out)
}

/// A line redrawn with carriage returns: the last frame stays, and any earlier frame that reports a problem.
fn frames(line: &str, out: &mut String) {
    let all: Vec<&str> = line.split('\r').filter(|f| !f.trim().is_empty()).collect();
    let Some((last, earlier)) = all.split_last() else {
        return;
    };
    let mut prev = "";
    for f in earlier {
        let (err, warn) = signal::scan(f);
        if *f != prev && f != last && (err || warn) {
            out.push_str(f.trim_end());
            out.push('\n');
        }
        prev = f;
    }
    out.push_str(last);
}

fn strip_codes(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut from) = (0, 0);
    while i < b.len() {
        let end = match b[i] {
            0x1b => escape(b, i),
            0x07 => (i + 1, false),
            // U+009B, the one-character form of ESC [
            0xc2 if b.get(i + 1) == Some(&0x9b) => csi(b, i + 2),
            0x08 => {
                out.push_str(&text[from..i]);
                if !out.ends_with('\n') {
                    out.pop();
                }
                i += 1;
                from = i;
                continue;
            }
            _ => {
                i += 1;
                continue;
            }
        };
        out.push_str(&text[from..i]);
        if end.1 && !out.ends_with(['\n', '\r']) {
            out.push('\r');
        }
        i = end.0;
        from = i;
    }
    out.push_str(&text[from..]);
    out
}

/// End of the escape sequence at `i`, and whether it restarts the line. Always lands on a character boundary.
fn escape(b: &[u8], i: usize) -> (usize, bool) {
    match b.get(i + 1) {
        Some(b'[') => csi(b, i + 2),
        Some(b']' | b'P' | b'_' | b'^' | b'X') => {
            // An unfinished string must not swallow the output, nor make the scan quadratic.
            for j in i + 2..b.len().min(i + 4096) {
                match b[j] {
                    0x07 => return (j + 1, false),
                    0x1b if b.get(j + 1) == Some(&b'\\') => return (j + 2, false),
                    b'\n' | 0x1b => break,
                    _ => {}
                }
            }
            (i + 2, false)
        }
        Some(b'(' | b')' | b'#' | b'%') if b.get(i + 2).is_some_and(|c| c.is_ascii_graphic()) => {
            (i + 3, false)
        }
        Some(c) if c.is_ascii_graphic() => (i + 2, false),
        _ => (i + 1, false),
    }
}

fn csi(b: &[u8], start: usize) -> (usize, bool) {
    let mut j = start;
    while j < b.len() && (0x20..0x40).contains(&b[j]) {
        j += 1;
    }
    match b.get(j) {
        // Erase line and "go to column" are how progress bars redraw.
        Some(c @ 0x40..=0x7e) => (
            j + 1,
            matches!(c, b'K') && b[start..j] == *b"2"
                || matches!(c, b'G') && matches!(&b[start..j], b"" | b"0" | b"1"),
        ),
        _ => (j, false),
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn terminal_output() {
        assert_eq!(
            clean("\x1b[31mred\x1b[0m \x1b]8;;http://x\x07link\x1b]8;;\x1b\\"),
            "red link"
        );
        assert_eq!(clean("10%\r50%\r100%\r\ndone\r\n"), "100%\ndone\n");
        assert_eq!(clean("error: disk full\r100%"), "error: disk full\n100%");
        assert_eq!(clean("warning: old file\r100%"), "warning: old file\n100%");
        assert_eq!(clean("a\x1b[2K\x1b[1Gb"), "b");
        assert_eq!(clean("b\x08bo\x08old"), "bold");
        assert_eq!(clean("\x1b]0;never closed\ntext"), "0;never closed\ntext");
        assert_eq!(clean("@@ -1 +1 @@\n-a\r\n+a\n"), "@@ -1 +1 @@\n-a\r\n+a\n");
        assert_eq!(clean("\x1b[é"), "é");
    }
}
