//! The integration tests of `taliesin-server`: one binary, a module per topic, each driving
//! the built `taliesin` binary as a real process. The checks that scan this crate's source
//! rather than run it are in core's `tests/it/repo.rs`.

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
