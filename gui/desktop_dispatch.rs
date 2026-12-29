//! Substituted only in the explicitly staged Linux GUI build.
use std::path::Path;

pub(super) const HELP_FOOTER: &str =
    "Guides: https://github.com/soulsteads/soulsteads-agent-forge/blob/main/docs/guide.md\nDesktop mode: integrated";

pub(super) fn launch(port: u16, open_setup: Option<&Path>) -> anyhow::Result<()> {
    soulsteads_platform_desktop_preview::run_product_app("forge", Some(port), open_setup)
        .map_err(|_| {
            agent_forge::settings::ConfigError(
                "Could not open the native Forge dashboard. Check your Linux graphical session and running Forge."
                    .into(),
            )
            .into()
        })
}
