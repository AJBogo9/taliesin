//! The integration tests of `taliesin-server`: one binary, a module per topic, each driving
//! the built `taliesin` binary as a real process. `kernel_start_is_retried.rs` and
//! `lsp_source_hygiene.rs` scan the crate's source instead and stay files of their own.

mod support;

mod build_errors;
mod build_output;
mod cells;
mod cli;
mod freeze;
mod hostile_input;
mod kernel_missing;
mod lsp;
mod preview;
mod project;
mod reproducible;
