//! Headless app guidance; no service or sibling executable is started.
use std::path::Path;

#[cfg(target_os = "linux")]
pub(super) const HELP_FOOTER: &str = "Guides: https://github.com/soulsteads/soulsteads-agent-forge/blob/main/docs/guide.md\nDesktop mode: headless";
#[cfg(not(target_os = "linux"))]
pub(super) const HELP_FOOTER: &str = "Guides: https://github.com/soulsteads/soulsteads-agent-forge/blob/main/docs/guide.md\nDesktop mode: unsupported";

pub(super) fn launch(port: u16, open_setup: Option<&Path>) -> anyhow::Result<()> {
    println!("Native desktop is not included in this headless build.");
    println!("Browser URL when Forge dashboard is running: http://127.0.0.1:{port}/");
    if let Some(path) = open_setup {
        println!("Private setup launcher: {}", path.display());
    }
    Ok(())
}
