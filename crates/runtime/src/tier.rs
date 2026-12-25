//! What a device or build can draw, apart from the look that a camera asks for.
use crate::{CookTarget, Defect, ExportTarget, Manifest, Project};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    /// The limits of WebGL2.
    #[default]
    Portable,
    /// WebGPU, or a native device with compute shaders.
    Standard,
    /// Native desktop devices with compute shaders.
    Advanced,
}

/// The tiers that a renderer may choose from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierRange {
    pub minimum: Tier,
    pub maximum: Tier,
}

impl Default for TierRange {
    fn default() -> Self {
        Self {
            minimum: Tier::Portable,
            maximum: Tier::Advanced,
        }
    }
}

impl Tier {
    pub(crate) fn is_portable(&self) -> bool {
        *self == Self::Portable
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Portable => "portable",
            Self::Standard => "standard",
            Self::Advanced => "advanced",
        }
    }
}

impl CookTarget {
    /// The highest tier that any device of this target has.
    pub const fn tier(self) -> Tier {
        match self {
            Self::Web | Self::Android | Self::Ios => Tier::Standard,
            Self::Windows | Self::Macos | Self::Linux => Tier::Advanced,
        }
    }
}

impl ExportTarget {
    pub const fn cook_target(self) -> CookTarget {
        match self {
            Self::WebStatic | Self::ItchHtml5Zip => CookTarget::Web,
            Self::Macos => CookTarget::Macos,
            Self::Linux => CookTarget::Linux,
            Self::Windows => CookTarget::Windows,
            Self::Android => CookTarget::Android,
            Self::Ios => CookTarget::Ios,
        }
    }
}

impl TierRange {
    /// The best allowed tier of a device. The browser preview of a game that no
    /// browser can run uses the best tier that browsers have.
    pub fn select(&self, device: Tier, target: CookTarget) -> Result<Tier> {
        let needed = self.minimum.min(target.tier());
        if device < needed {
            let browser = if target == CookTarget::Web {
                " and a browser with WebGPU"
            } else {
                ""
            };
            let message = format!(
                "This game needs a graphics device with the {} rendering tier{browser}. \
                 This one has the {} tier",
                needed.name(),
                device.name(),
            );
            return Err(Defect::new(Defect::GRAPHICS, message).into());
        }
        Ok(device.min(self.maximum))
    }
}

impl Manifest {
    pub fn tiers(&self) -> TierRange {
        TierRange {
            minimum: self.tier,
            maximum: self.forced_tier.unwrap_or(Tier::Advanced),
        }
    }

    /// Draw on one tier even if the device has a better one, to compare them.
    pub fn force_tier(&mut self, tier: Tier) -> Result<()> {
        ensure!(
            tier >= self.tier,
            "game.toml requires the {} rendering tier, which is above {}",
            self.tier.name(),
            tier.name()
        );
        self.tier = tier;
        self.forced_tier = Some(tier);
        Ok(())
    }
}

impl Project {
    /// Refuse to build for a target whose devices all lack the minimum tier.
    pub fn check_tier(&self, target: CookTarget) -> Result<()> {
        let (needed, best) = (self.manifest.tier, target.tier());
        ensure!(
            needed <= best,
            "{} builds support up to the {} rendering tier, but game.toml requires {}",
            serde_json::json!(target).as_str().unwrap_or_default(),
            best.name(),
            needed.name()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_gets_the_best_tier_of_its_device() {
        let range = |minimum, maximum| TierRange { minimum, maximum };
        let tiers = [Tier::Portable, Tier::Standard, Tier::Advanced];
        for tier in tiers {
            let any = TierRange::default();
            assert_eq!(any.select(tier, CookTarget::Linux).unwrap(), tier);
            let forced = range(tier, tier);
            let selected = forced.select(Tier::Advanced, CookTarget::Linux);
            assert_eq!(selected.unwrap(), tier);
        }
        let high = range(Tier::Advanced, Tier::Advanced);
        let error = high.select(Tier::Standard, CookTarget::Linux).unwrap_err();
        assert_eq!(crate::error_code(&error), "RG-GRAPHICS");
        // Only the preview gets here, because the export was refused.
        let preview = high.select(Tier::Standard, CookTarget::Web);
        assert_eq!(preview.unwrap(), Tier::Standard);
        let error = high.select(Tier::Portable, CookTarget::Web).unwrap_err();
        assert!(error.to_string().contains("WebGPU"), "{error}");
    }
}
