//! As much HTTP/1.1 as a page on the same computer needs: one request per connection, small bodies, short timeouts.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;
const DEADLINE: Duration = Duration::from_secs(10);

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub host: String,
    pub token: Option<String>,
    pub body: Vec<u8>,
}

pub struct Reply {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
    pub download: Option<&'static str>,
}

/// Err is the status to answer with, 0 for "just close".
pub fn read(mut stream: &TcpStream) -> Result<Request, u16> {
    let start = Instant::now();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut more = |data: &mut Vec<u8>| -> Result<(), u16> {
        // The total time is limited too, so a client that sends byte by byte does not hold the thread.
        if start.elapsed() > DEADLINE {
            return Err(408);
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => Err(0),
            Ok(n) => {
                data.extend_from_slice(&chunk[..n]);
                Ok(())
            }
        }
    };
    let end = loop {
        let at = data.windows(4).position(|w| w == b"\r\n\r\n");
        if at.unwrap_or(data.len()) > MAX_HEAD {
            return Err(431);
        }
        if let Some(at) = at {
            break at;
        }
        more(&mut data)?;
    };
    let mut body = data.split_off(end + 4);
    let mut r = parse(std::str::from_utf8(&data[..end]).map_err(|_| 400u16)?)?;
    let length = r.1;
    while body.len() < length {
        more(&mut body)?;
    }
    body.truncate(length);
    r.0.body = body;
    Ok(r.0)
}

fn parse(head: &str) -> Result<(Request, usize), u16> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
        (first.next(), first.next(), first.next(), first.next())
    else {
        return Err(400);
    };
    if !target.starts_with('/') {
        return Err(400);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (mut host, mut token, mut length) = (None, None, None);
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        let value = value.trim();
        // A repeated header could be read differently by someone else, so it is refused.
        let slot = match name.to_ascii_lowercase().as_str() {
            "host" => &mut host,
            "x-tokwisp-token" => &mut token,
            "content-length" => &mut length,
            "transfer-encoding" => return Err(411),
            _ => continue,
        };
        if slot.replace(value.to_string()).is_some() {
            return Err(400);
        }
    }
    let length = match length {
        None => 0,
        Some(l) if l.bytes().all(|b| b.is_ascii_digit()) => l.parse().map_err(|_| 413u16)?,
        Some(_) => return Err(400),
    };
    if length > MAX_BODY {
        return Err(413);
    }
    let host = host.ok_or(400u16)?;
    Ok((
        Request {
            method: method.into(),
            path: path.into(),
            query: query.into(),
            host,
            token,
            body: vec![],
        },
        length,
    ))
}

pub fn write(mut stream: &TcpStream, r: &Reply) {
    let reason = match r.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    };
    let download = r.download.map_or(String::new(), |n| {
        format!("Content-Disposition: attachment; filename=\"{n}\"\r\n")
    });
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{download}\
         Connection: close\r\n\
         Cache-Control: no-store\r\n\
         Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n\
         X-Content-Type-Options: nosniff\r\n\
         X-Frame-Options: DENY\r\n\
         Referrer-Policy: no-referrer\r\n\
         Cross-Origin-Opener-Policy: same-origin\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\n\
         Permissions-Policy: camera=(), microphone=(), geolocation=()\r\n\r\n",
        r.status,
        r.kind,
        r.body.len()
    );
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(&r.body))
        .and_then(|_| stream.flush());
    // Unread input (a refused body) would turn into a reset that can swallow the answer, so read a little of it first.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut sink = [0u8; 4096];
    for _ in 0..32 {
        if !matches!(stream.read(&mut sink), Ok(n) if n > 0) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_ambiguous_requests() {
        assert!(parse("GET /a?b=c HTTP/1.1\r\nHost: x").is_ok());
        for bad in [
            "GET / HTTP/1.1",
            "GET / HTTP/1.1\r\nHost: a\r\nhost: b",
            "GET http://evil/ HTTP/1.1\r\nHost: a",
            "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked",
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: +5",
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 999999999",
            "GET / HTTP/2\r\nHost: a",
            "GET / x HTTP/1.1\r\nHost: a",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
