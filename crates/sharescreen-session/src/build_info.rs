//! This build's identity, reported in Hello and Capabilities and shown in diagnostics.

/// This build: `<commit time>-<12 hex digits of the commit>`, plus `-d<build time>` for a
/// build of uncommitted changes. Empty when the build script did not set it.
pub const BUILD: &str = env!("SHARESCREEN_BUILD_ID");
/// This app's release, as Hello reports it.
pub const APP_VERSION: &str = env!("SHARESCREEN_APP_VERSION");
