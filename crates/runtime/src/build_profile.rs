use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(
    Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "kebab-case")]
pub enum ExportTarget {
    WebStatic,
    ItchHtml5Zip,
    Macos,
    Linux,
    Windows,
    Android,
    Ios,
}

impl ExportTarget {
    pub const ALL: [Self; 7] = [
        Self::WebStatic,
        Self::ItchHtml5Zip,
        Self::Macos,
        Self::Linux,
        Self::Windows,
        Self::Android,
        Self::Ios,
    ];

    pub fn is_web(self) -> bool {
        matches!(self, Self::WebStatic | Self::ItchHtml5Zip)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BuildMode {
    Development,
    Release,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BuildOptions {
    pub harden: bool,
    pub encrypt_assets: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inspector: bool,
    /// Show the engine version and commit in a corner of the page.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub version_label: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildProfile {
    pub mode: BuildMode,
    pub targets: Vec<ExportTarget>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<ExportTarget, BuildOptions>,
}

impl BuildProfile {
    pub(crate) fn validate(&self, name: &str) -> Result<()> {
        ensure!(
            (1..=64).contains(&name.len())
                && name.as_bytes()[0].is_ascii_lowercase()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "invalid build profile name {name:?}"
        );
        let selected: BTreeSet<_> = self.targets.iter().collect();
        ensure!(
            !selected.is_empty(),
            "build profile {name} requires at least one target"
        );
        ensure!(
            selected.len() == self.targets.len(),
            "build profile {name} repeats a target"
        );
        for (target, options) in &self.options {
            ensure!(
                selected.contains(target),
                "build profile {name} has options for an unselected target {target:?}"
            );
            ensure!(
                target.is_web() || !options.encrypt_assets,
                "build profile {name} asset encryption requires a web target"
            );
            ensure!(
                target.is_web() || !options.version_label,
                "build profile {name} version label requires a web target"
            );
            ensure!(
                *target != ExportTarget::Android || !options.harden,
                "build profile {name} cannot compact scripts for Android yet"
            );
            ensure!(
                !options.inspector || (target.is_web() && self.mode == BuildMode::Development),
                "build profile {name} inspector requires a web development build"
            );
        }
        Ok(())
    }
}
