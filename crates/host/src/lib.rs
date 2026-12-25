//! Everything a native player does that is not specific to one system: the
//! simulation loop, HUD layout, controls menu, saves, sound and error window.
//! A platform supplies the interfaces in [`platform`].
#[cfg(all(not(target_arch = "wasm32"), feature = "embedded-fonts"))]
pub mod fonts;
#[cfg(not(target_arch = "wasm32"))]
mod loading;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_audio;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_checkpoint;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_controls;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_failure;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_host;
#[cfg(not(target_arch = "wasm32"))]
pub mod platform;
#[cfg(not(target_arch = "wasm32"))]
pub mod player;
#[cfg(not(target_arch = "wasm32"))]
mod ui_css;
#[cfg(not(target_arch = "wasm32"))]
pub mod ui_flow;
pub mod ui_font;
pub mod ui_html;
pub mod ui_layout;
#[cfg(not(target_arch = "wasm32"))]
pub mod ui_shape;
