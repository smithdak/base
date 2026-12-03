#![no_main]

use base_cli::commands::hook::evaluate_pre_tool;
use libfuzzer_sys::fuzz_target;
use serde_json::Value;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(event) = serde_json::from_str::<Value>(text) else {
        return;
    };
    // No config/project root: exercises the default guardrails and the parser on arbitrary JSON.
    let _ = evaluate_pre_tool(&event, None, None, None, "main", Some("feature"));
});
