//! The loading indicator of native players, made of HUD boxes so that every
//! platform can draw it. The web player has its own in `web/index.html`.
use crate::{
    platform::Display,
    ui_layout::{HudLayout, HudRect, PlacedHudNode},
};
use anyhow::Result;
use rgine_runtime::{Loading, LoadingIndicator};
use std::time::Duration;

/// Shorter loads show nothing, because a flash would only distract.
pub const DELAY: Duration = Duration::from_millis(180);

const DOTS: usize = 10;

/// `alone` is before the first scene, when nothing else is on the screen.
pub fn layout(
    loading: &Loading,
    elapsed: Duration,
    progress: f32,
    alone: bool,
    display: Display,
) -> Result<HudLayout> {
    let [color, background] = loading.colors()?;
    let (width, height) = (
        display.viewport.width as f32,
        display.viewport.height as f32,
    );
    let mut layout = HudLayout::default();
    let mut fill = |x, y, width, height, [r, g, b]: [f32; 3], alpha| {
        let rect = HudRect {
            x,
            y,
            width,
            height,
        };
        let mut node = PlacedHudNode::empty("rgine-loading".into(), rect);
        node.background = Some([r, g, b, alpha]);
        layout.nodes.push(node);
    };
    // Light indicators stay visible over a light scene.
    let shade = if alone { 1. } else { 0.4 };
    if alone || loading.indicator != LoadingIndicator::None {
        fill(0., 0., width, height, background, shade);
    }
    let scale = display.hud_scale;
    let (x, y) = (width / 2., height / 2.);
    match loading.indicator {
        LoadingIndicator::None => {}
        LoadingIndicator::Spinner => {
            let head = elapsed.as_secs_f32() / 0.9;
            for dot in 0..DOTS {
                let place = dot as f32 / DOTS as f32;
                let (sin, cos) = (place * std::f32::consts::TAU).sin_cos();
                let size = 6. * scale;
                // The dots fade behind a head that goes around clockwise.
                let alpha = 1. - 0.85 * (head - place).rem_euclid(1.);
                fill(
                    x + sin * 20. * scale - size / 2.,
                    y - cos * 20. * scale - size / 2.,
                    size,
                    size,
                    color,
                    alpha,
                );
            }
        }
        LoadingIndicator::Bar => {
            let (length, thick) = ((280. * scale).min(width * 0.6), 8. * scale);
            let (left, top) = (x - length / 2., y - thick / 2.);
            fill(left, top, length, thick, color, 0.25);
            fill(left, top, length * progress, thick, color, 1.);
            // A light that passes shows that the game still runs.
            let (light, at) = (length * 0.15, (elapsed.as_secs_f32() / 1.4).fract());
            let start = (length + light) * at - light;
            let end = (start + light).min(length);
            fill(
                left + start.max(0.),
                top,
                end - start.max(0.),
                thick,
                [1.; 3],
                0.4,
            );
        }
    }
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgine_runtime::Viewport;

    fn boxes(indicator: LoadingIndicator, millis: u64, progress: f32, alone: bool) -> HudLayout {
        let display = Display {
            viewport: Viewport {
                width: 800,
                height: 600,
                insets: Default::default(),
            },
            hud_scale: 1.,
        };
        let loading = Loading {
            indicator,
            ..Default::default()
        };
        layout(
            &loading,
            Duration::from_millis(millis),
            progress,
            alone,
            display,
        )
        .unwrap()
    }

    #[test]
    fn the_spinner_turns_and_the_bar_fills() {
        let spinner = |millis| boxes(LoadingIndicator::Spinner, millis, 0., true);
        assert_eq!(spinner(200).nodes.len(), 1 + DOTS);
        assert_ne!(spinner(200), spinner(216));
        let fill = |progress| boxes(LoadingIndicator::Bar, 200, progress, true).nodes[2].rect;
        assert_eq!(fill(0.).width, 0.);
        assert_eq!(fill(0.5).as_array(), [260., 296., 140., 8.]);
        for millis in (0..1400).step_by(50) {
            for node in &boxes(LoadingIndicator::Bar, millis, 1., true).nodes[1..] {
                let rect = node.rect;
                assert!(rect.x >= 260. && rect.width >= 0. && rect.x + rect.width <= 540.01);
            }
        }
        assert!(
            boxes(LoadingIndicator::None, 200, 0., false)
                .nodes
                .is_empty()
        );
    }
}
