//! The compressor for the browser: `compress(text, command, exit_code, mode)` returns a JSON string.
//!
//! Build: `cargo build -p tokwisp-wasm --target wasm32-unknown-unknown --release --config 'profile.release.opt-level="z"' --config 'profile.release.lto="fat"'`,
//! then `wasm-bindgen --target web` on the result.
use tokwisp_compress::{Input, Mode};
use tokwisp_tokens::estimate;
use wasm_bindgen::prelude::*;

/// `command` may be empty and `exit_code` undefined. An unknown `mode` means balanced.
#[wasm_bindgen]
pub fn compress(text: &str, command: &str, exit_code: Option<i32>, mode: &str) -> String {
    let command = Some(command.trim()).filter(|c| !c.is_empty());
    let out = tokwisp_compress::compress(&Input {
        text,
        command,
        exit_code,
        mode: mode.parse().unwrap_or(Mode::Balanced),
        query: None,
    });
    serde_json::json!({
        "original_tokens": estimate(text),
        "optimized_tokens": estimate(&out.text),
        "kind": out.kind,
        "mode": out.mode,
        "lossy": out.lossy,
        "omitted_lines": out.omitted_lines,
        "steps": out.steps,
        "text": out.text,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn json_shape() {
        let text = "test a::one ... ok\n".repeat(40)
            + "test a::two ... FAILED\n\ntest result: FAILED. 40 passed; 1 failed\n";
        let v: serde_json::Value =
            serde_json::from_str(&super::compress(&text, "", None, "auto")).unwrap();
        assert_eq!(
            (v["kind"].as_str(), v["mode"].as_str(), v["lossy"].as_bool()),
            (Some("test"), Some("balanced"), Some(true))
        );
        assert!(v["text"]
            .as_str()
            .unwrap()
            .contains("test a::two ... FAILED"));
        assert!(v["optimized_tokens"].as_u64() < v["original_tokens"].as_u64());
        assert!(
            v["steps"][0]["tokens_saved"].as_u64() > Some(0)
                && v["omitted_lines"].as_u64() > Some(0)
        );
    }
}
