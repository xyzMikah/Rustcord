//! Your own plugins, like Vencord's `src/userplugins`.
//!
//! Make a folder here for each plugin, with a `mod.rs` that defines
//! `pub static PLUGIN: Plugin` with `user: true`, add `pub mod <name>;`
//! below, and add `&userplugins::<name>::PLUGIN` to `PLUGINS` in
//! `plugins/mod.rs`.
