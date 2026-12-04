//! Test-only helpers shared across the server crate's `#[cfg(test)]` modules.

use serde_json::Value;

/// Parse a serialized websocket message back into JSON for assertions.
pub fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}

/// The interpreter a live-kernel test runs against: `TALIESIN_PYTHON`, or `None` to skip.
/// Under `TALIESIN_REQUIRE_KERNEL` a missing interpreter fails the test instead of
/// skipping it, so a gate that asked for the live-kernel tests cannot pass without them.
pub fn live_python() -> Option<std::path::PathBuf> {
    if let Some(py) = std::env::var_os("TALIESIN_PYTHON") {
        return Some(py.into());
    }
    assert!(
        std::env::var_os("TALIESIN_REQUIRE_KERNEL").is_none(),
        "TALIESIN_REQUIRE_KERNEL is set but TALIESIN_PYTHON is unset: this live-kernel test \
         would skip. Point TALIESIN_PYTHON at a python with ipykernel."
    );
    eprintln!("SKIPPED (no live kernel): set TALIESIN_PYTHON to run this test.");
    None
}
