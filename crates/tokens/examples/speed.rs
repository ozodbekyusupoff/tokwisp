//! Time of a cold exact count, a warm one and an estimate of one file.
use std::time::Instant;
use tokwisp_tokens::{count, estimate};

fn main() {
    let path = std::env::args().nth(1).expect("usage: speed <file>");
    let text = String::from_utf8_lossy(&std::fs::read(path).expect("readable file")).into_owned();
    let time = |label: &str, f: &dyn Fn() -> usize| {
        let t = Instant::now();
        let n = f();
        println!(
            "{label:<20}{n:>9} tokens {:>10.3} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    };
    println!("{} bytes", text.len());
    time("estimate", &|| estimate(&text));
    time("exact, cold, short", &|| {
        count("hello world", Some("gpt-5")).tokens
    });
    time("exact, warm", &|| count(&text, Some("gpt-5")).tokens);
}
