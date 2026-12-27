//! What one hook pays: open + store a 100 KB original + one event, in a fresh process.
use std::time::Instant;
use tokwisp_store::*;

fn main() {
    let dir = std::env::temp_dir().join("tokwisp-hook-cost");
    let text: String = (0..1600)
        .map(|i| {
            format!(
                "  PASS src/module{i}/file.test.ts ({} ms) token count ok, id {:08x}\n",
                i % 97,
                i * 2_654_435_761u64 as usize
            )
        })
        .collect();
    let cfg = Config::default();
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let s = Store::open_at(&dir.join("t.db")).unwrap();
    let open = ms(t);
    let r = s.put("p", &text, &cfg).unwrap();
    let put = ms(t) - open;
    s.add_event(&Event {
        tool: "Bash:npm test".into(),
        reference: Some(r),
        ..Default::default()
    })
    .unwrap();
    println!(
        "{} bytes: open {open:.2} ms, put {put:.2} ms, event {:.2} ms, total {:.2} ms",
        text.len(),
        ms(t) - open - put,
        ms(t)
    );
    let t = Instant::now();
    std::hint::black_box(redact(&text));
    println!("redact again, warm: {:.2} ms", ms(t));
}
