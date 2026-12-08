//! The integration tests of `taliesin-core`: one binary, a module per topic. `cwd.rs` is a
//! binary of its own because its tests move the process working directory.

mod support;

mod assets;
mod cells;
mod cite;
mod corpus;
mod diagnostics;
mod hover_prefetch;
mod includes;
mod live_edit;
mod nav_menu;
mod page;
mod personas;
mod repo;
mod scroll_a11y;
mod site;
mod tech_blog;
mod token_contract;
