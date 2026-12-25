//! What players show while a game or a scene loads.
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The indicator that covers the start of a game and marks longer scene loads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Loading {
    /// Defaults to `spinner`.
    pub indicator: LoadingIndicator,
    /// Color of the indicator as `#rrggbb`. Defaults to white.
    pub color: String,
    /// Color behind it before the first scene shows, as `#rrggbb`.
    pub background: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LoadingIndicator {
    /// A turning ring.
    #[default]
    Spinner,
    /// A bar that fills as content arrives.
    Bar,
    None,
}

impl LoadingIndicator {
    pub fn name(self) -> &'static str {
        match self {
            Self::Spinner => "spinner",
            Self::Bar => "bar",
            Self::None => "none",
        }
    }
}

impl Default for Loading {
    fn default() -> Self {
        Self {
            indicator: LoadingIndicator::Spinner,
            color: "#ffffff".into(),
            background: "#101216".into(),
        }
    }
}

impl Loading {
    pub(crate) fn validate(&self) -> Result<()> {
        parse(&self.color).context("game.toml: loading color")?;
        parse(&self.background).context("game.toml: loading background")?;
        Ok(())
    }

    /// Red, green and blue from 0 to 1, as written.
    pub fn colors(&self) -> Result<[[f32; 3]; 2]> {
        Ok([parse(&self.color)?, parse(&self.background)?])
    }
}

fn parse(color: &str) -> Result<[f32; 3]> {
    let digits = color.strip_prefix('#').unwrap_or_default();
    ensure!(
        digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()),
        "`{color}` must have the form #rrggbb"
    );
    let value = u32::from_str_radix(digits, 16)?;
    Ok([16, 8, 0].map(|shift| (value >> shift & 255) as f32 / 255.))
}

#[cfg(test)]
mod tests {
    use super::{Loading, LoadingIndicator};

    #[test]
    fn loading_settings_have_defaults_and_reject_other_colors() {
        let read = |source: &str| serde_json::from_str::<Loading>(source).unwrap();
        assert_eq!(read("{}"), Loading::default());
        let bar = read(r##"{"indicator":"bar","color":"#ff8000"}"##);
        assert_eq!(bar.indicator, LoadingIndicator::Bar);
        assert_eq!(bar.colors().unwrap()[0], [1., 128. / 255., 0.]);
        // The web page contains the text of a color, so nothing else may pass.
        for color in ["red", "#fff", "#ff80000", "#ff80;}", "#+f8000", "é#12345"] {
            let source = serde_json::json!({ "color": color }).to_string();
            assert!(read(&source).validate().is_err(), "{color}");
        }
    }
}
