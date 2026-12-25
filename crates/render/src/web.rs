use super::*;
use crate::{
    ui_html::{HudDocument, HudStateCheck},
    ui_layout::HudPointerRouter,
    ui_overlay::UiOverlay,
};
use rgine_runtime::{
    BuildIdentity, CookTarget, Defect, DeviceClass, FailureReport, Gamepad, Input, InputMapper,
    PREFERENCES, Pointer, Project, Viewport,
};
use serde::Deserialize;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;
mod decode;
mod timing;
use timing::GpuTimer;

#[wasm_bindgen]
pub struct Player {
    game: Session,
    renderer: Renderer,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    backend: String,
    timer: Option<GpuTimer>,
    ui: UiOverlay,
    hud: Option<HudDocument>,
    hud_scene: String,
    hud_insets: [u32; 4],
    hud_scale: f32,
    hud_router: HudPointerRouter,
    canvas_ui: bool,
    hud_locale: String,
    /// The next tick tells the scene's `view` function about the new locale.
    locale_changed: bool,
    hud_check: HudStateCheck,
    build: BuildIdentity,
    log_cursor: u64,
    inputs: InputMapper,
}

/// What the page reads from one entry of `navigator.getGamepads()`.
#[derive(Deserialize)]
struct BrowserPad {
    index: u32,
    id: String,
    standard: bool,
    buttons: Vec<f32>,
    axes: Vec<f32>,
}

fn device_class(name: &str) -> Result<DeviceClass, JsError> {
    match name {
        "keyboard" => Ok(DeviceClass::Keyboard),
        "gamepad" => Ok(DeviceClass::Gamepad),
        _ => Err(JsError::new("unknown device class")),
    }
}

fn scene_hud(game: &Session) -> Result<Option<HudDocument>> {
    let id = format!("ui-{}", game.frame.scene);
    game.assets
        .payload(&id)
        .map(|bytes| HudDocument::parse(bytes, &game.project.manifest.actions))
        .transpose()
}

fn supply(project: &mut Project, files: &js_sys::Map) -> Result<()> {
    let mut batch = rgine_runtime::Sources::new();
    for key in files.keys() {
        let key = key.map_err(|_| anyhow::anyhow!("invalid transfer key"))?;
        let path = key
            .as_string()
            .ok_or_else(|| anyhow::anyhow!("expected a path"))?;
        if project.is_deferred(&path) {
            let bytes = files.get(&key);
            let data = bytes
                .dyn_into::<js_sys::Uint8Array>()
                .map_err(|_| anyhow::anyhow!("expected bytes for {path}"))?;
            batch.insert(path, data.to_vec().into());
        }
    }
    project.supply(batch)
}

fn read_project(
    files: &js_sys::Map,
    previous: Option<&Project>,
    index: &str,
    decoded: Option<js_sys::Map>,
) -> Result<Project, JsError> {
    let index = serde_json::from_str(index)?;
    let mut project = Project::read_indexed(previous, Some(&index), |path| {
        let bytes = files.get(&JsValue::from_str(path));
        if bytes.is_undefined() {
            return previous
                .and_then(|p| p.sources.get(path))
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("missing {path}"));
        }
        Ok(bytes
            .dyn_into::<js_sys::Uint8Array>()
            .map_err(|_| anyhow::anyhow!("expected bytes for {path}"))?
            .to_vec()
            .into())
    })
    .map_err(js_error)?;
    supply(&mut project, files).map_err(js_error)?;
    if let Some(batch) = decoded {
        project.defer_decoding();
        decode::supply(&mut project, &batch)?;
    }
    Ok(project)
}

fn load_error(error: anyhow::Error) -> JsValue {
    let message = js_sys::Error::new(&format!("{error:#}"));
    let code = JsValue::from_str(rgine_runtime::error_code(&error));
    let _ = js_sys::Reflect::set(&message, &"code".into(), &code);
    let request = error
        .downcast_ref::<rgine_runtime::AssetRequest>()
        .map(|request| ("assetPaths", &request.0))
        .or_else(|| {
            error
                .downcast_ref::<rgine_runtime::DecodeRequest>()
                .map(|request| ("decodePaths", &request.0))
        });
    if let Some((key, requested)) = request {
        let paths = requested
            .iter()
            .map(|s| JsValue::from_str(s))
            .collect::<js_sys::Array>();
        let _ = js_sys::Reflect::set(&message, &key.into(), &paths);
    }
    message.into()
}

/// Runs when the module loads, so every later panic keeps its message.
#[wasm_bindgen(start)]
pub fn install_panic_hook() {
    rgine_runtime::install_panic_hook();
}

/// The message and source location of a panic since the last call.
#[wasm_bindgen]
pub fn take_panic() -> Option<String> {
    rgine_runtime::take_panic().map(|panic| panic.message)
}

#[wasm_bindgen]
impl Player {
    #[wasm_bindgen(js_name = start)]
    pub async fn start(
        canvas: HtmlCanvasElement,
        files: js_sys::Map,
        seed: u32,
        webgl: bool,
        index: &str,
        profile: bool,
        decoded: Option<js_sys::Map>,
    ) -> Result<Player, JsValue> {
        let project = read_project(&files, None, index, decoded)?;
        let mut game = Session::start(project, seed).map_err(load_error)?;
        let instance = wgpu::util::new_instance_with_webgpu_detection(&wgpu::InstanceDescriptor {
            backends: if webgl {
                wgpu::Backends::GL
            } else {
                wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL
            },
            ..Default::default()
        })
        .await;
        let size = wgpu::Extent3d {
            width: canvas.width(),
            height: canvas.height(),
            depth_or_array_layers: 1,
        };
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(JsError::from)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(JsError::from)?;
        let config = surface
            .get_default_config(&adapter, size.width, size.height)
            .ok_or_else(|| JsError::new("no compatible surface format"))?;
        let backend = adapter.get_info().backend;
        let mut renderer = Renderer::new(
            &adapter,
            config.format,
            profile && backend == wgpu::Backend::BrowserWebGpu,
            &game.project.manifest.tiers(),
        )
        .await
        .map_err(load_error)?;
        let needed = game.project.manifest.tier;
        if renderer.tier < needed {
            // An export for the web refuses such a project. The preview shows it.
            let message = format!(
                "drawn on the {} tier, because browsers lack the minimum tier {}",
                renderer.tier.name(),
                needed.name()
            );
            game.write_log(rgine_runtime::Level::Warning, "rendering", &message);
        }
        // The browser checks shaders in the background, so wait for all of them
        // here instead of showing scenes without some surfaces. The first frame
        // reports a rejected one, so that the player can continue without it.
        let project = &game.project;
        if !project.manifest.materials.is_empty() {
            renderer
                .prepare_materials(project, project.manifest.materials.keys())
                .map_err(load_error)?;
            if let Some(materials) = &mut renderer.materials {
                for pending in materials.take_pending() {
                    wasm_bindgen_futures::JsFuture::from(pending).await?;
                }
            }
        }
        let ui = UiOverlay::new(&renderer.device, config.format).map_err(js_error)?;
        let hud = scene_hud(&game).map_err(js_error)?;
        let hud_locale = game
            .project
            .manifest
            .localization
            .as_ref()
            .map(|catalog| catalog.default.clone())
            .unwrap_or_default();
        let canvas_ui = hud.as_ref().is_some_and(|hud| {
            hud.canvas_ready()
                && hud.canvas_locale_ready(game.project.manifest.localization.as_ref(), &hud_locale)
        });
        let hud_scene = game.frame.scene.clone();
        surface.configure(&renderer.device, &config);
        let inputs =
            InputMapper::new(&game.project.manifest, Some(CookTarget::Web)).map_err(js_error)?;
        Ok(Self {
            game,
            renderer,
            surface,
            config,
            backend: format!("{backend:?}"),
            timer: None,
            ui,
            hud,
            hud_scene,
            hud_insets: [0; 4],
            hud_scale: 1.,
            hud_router: HudPointerRouter::default(),
            canvas_ui,
            hud_locale,
            locale_changed: false,
            hud_check: HudStateCheck::default(),
            build: BuildIdentity::default(),
            log_cursor: 0,
            inputs,
        })
    }

    /// Read the build mode and identity from the package index.
    pub fn set_identity(&mut self, index: &str) -> Result<(), JsError> {
        self.build = serde_json::from_str(index)?;
        self.game.set_mode(self.build.mode());
        Ok(())
    }

    /// Records written since the last call, or nothing when there are none.
    pub fn take_log(&mut self) -> Option<String> {
        let records: Vec<_> = self
            .game
            .log()
            .follow(&mut self.log_cursor)
            .map(|record| serde_json::json!({"level":record.level, "text":record.to_string()}))
            .collect();
        (!records.is_empty()).then(|| serde_json::Value::from(records).to_string())
    }

    /// Report work the committed tick dropped and HUD keys its state lacks.
    pub fn check(&mut self) -> Result<(), JsValue> {
        self.game
            .check_pools()
            .and_then(|()| self.hud_check.check(&self.game))
            .map_err(load_error)
    }

    pub fn failure_report(
        &self,
        code: &str,
        message: &str,
        count: u64,
        platform: &str,
        trace: Option<String>,
    ) -> String {
        FailureReport {
            code,
            message,
            count,
            build: &self.build,
            platform: &format!("web, {platform}"),
            graphics: &self.backend,
            game: Some(&self.game),
            trace: trace.as_deref(),
        }
        .to_string()
    }

    pub fn backend(&self) -> String {
        self.backend.clone()
    }

    pub fn canvas_hud(&mut self) -> Result<bool, JsError> {
        self.sync_hud().map_err(js_error)?;
        Ok(self.canvas_ui)
    }

    /// Whether the canvas HUD has its own button for the controls menu.
    pub fn hud_opens_controls(&self) -> bool {
        self.canvas_ui && self.hud.as_ref().is_some_and(HudDocument::opens_controls)
    }

    pub fn set_hud_locale(&mut self, tag: &str) -> Result<(), JsError> {
        let Some(localization) = self.game.project.manifest.localization.as_ref() else {
            return Err(JsError::new("HUD localization is not configured"));
        };
        if !localization.locales.contains_key(tag) {
            return Err(JsError::new("unavailable HUD locale"));
        }
        self.locale_changed |= self.hud_locale != tag;
        self.hud_locale = tag.to_owned();
        self.sync_hud().map_err(js_error)?;
        self.canvas_ui = self.hud.as_ref().is_some_and(|hud| {
            hud.canvas_ready()
                && hud.canvas_locale_ready(
                    self.game.project.manifest.localization.as_ref(),
                    &self.hud_locale,
                )
        });
        self.hud_router.clear();
        Ok(())
    }

    pub fn set_hud_insets(&mut self, top: u32, right: u32, bottom: u32, left: u32, scale: f32) {
        self.hud_insets = [top, right, bottom, left];
        self.hud_scale = scale;
    }

    /// The project's HUD scale on a page of this size in CSS pixels, or nothing
    /// if the project sets none.
    pub fn ui_scale(&self, width: f32, height: f32) -> Option<f32> {
        let scale = self.game.project.manifest.ui_scale?;
        Some(scale.factor(width, height))
    }

    pub fn hud_pointer(&mut self, serialized: &str) -> Result<String, JsError> {
        self.sync_hud().map_err(js_error)?;
        if !self.canvas_ui {
            return Ok(r#"{"consumed":false,"action":null}"#.into());
        }
        let pointer: Pointer = serde_json::from_str(serialized)?;
        let viewport = Viewport {
            width: self.config.width,
            height: self.config.height,
            insets: self.hud_insets,
        };
        let layout = self
            .hud
            .as_ref()
            .unwrap()
            .layout_localized(
                viewport,
                self.game
                    .project
                    .manifest
                    .hud_scale(viewport, self.hud_scale),
                self.game.frame.hud_values(),
                self.game.project.manifest.localization.as_ref(),
                Some(&self.hud_locale),
                Some(&self.inputs),
            )
            .map_err(js_error)?;
        let route = self.hud_router.route(Some(&layout), pointer);
        Ok(
            serde_json::json!({"consumed":route.pointer.is_none(),"action":route.action,"capture":route.capture})
                .to_string(),
        )
    }

    /// Whether the active canvas HUD shows an element that needs the cursor.
    pub fn hud_frees_mouse(&self) -> bool {
        let shown = |hud: &HudDocument| hud.frees_mouse(self.game.frame.hud_values());
        self.canvas_ui && self.hud.as_ref().is_some_and(shown)
    }

    /// Whether the active canvas HUD shows a button that captures the mouse.
    pub fn hud_captures(&self) -> bool {
        let shown = |hud: &HudDocument| hud.captures(self.game.frame.hud_values());
        self.canvas_ui && self.hud.as_ref().is_some_and(shown)
    }

    /// Whether clicks on the active scene leave the mouse free.
    pub fn free_mouse(&self) -> bool {
        self.game.project.scenes[&self.game.frame.scene].free_mouse
    }

    /// Start a fresh window, dropping any outstanding reads from the prior scene.
    pub fn set_gpu_timing(&mut self, enabled: bool) -> bool {
        self.renderer.timestamps = None;
        self.timer = if enabled {
            GpuTimer::new(&mut self.renderer)
        } else {
            None
        };
        self.timer.is_some()
    }

    pub fn take_gpu_timings(&mut self) -> Option<String> {
        self.timer.as_mut().map(GpuTimer::take)
    }

    /// Whether a camera of the active scene draws on a pixel grid. The canvas
    /// then needs one texel per device pixel.
    pub fn has_pixel_views(&self) -> bool {
        let scene = &self.game.project.scenes[&self.game.frame.scene];
        scene.views.iter().any(|view| view.grid.is_some())
    }

    pub fn snapshot(&self) -> String {
        self.game.snapshot().to_string()
    }

    #[cfg(feature = "scene-inspector")]
    pub fn inspector_hierarchy(&self) -> String {
        self.game.inspector_hierarchy().to_string()
    }

    #[cfg(feature = "scene-inspector")]
    pub fn inspector_entity(&self, scene: &str, id: &str) -> Result<String, JsError> {
        Ok(self
            .game
            .inspector_entity(scene, id)
            .map_err(js_error)?
            .to_string())
    }

    #[cfg(feature = "scene-inspector")]
    pub fn inspector_edit(&mut self, scene: &str, id: &str, edit: &str) -> Result<(), JsError> {
        let edit = serde_json::from_str(edit)?;
        self.game
            .inspector_edit(scene, id, edit)
            .map_err(js_error)?;
        self.renderer.scene.clear();
        Ok(())
    }

    #[cfg(all(
        feature = "scene-inspector",
        any(feature = "physics-2d", feature = "physics-3d")
    ))]
    pub fn inspector_body(&self, scene: &str, id: &str) -> Result<String, JsError> {
        let body = self.game.inspector_body(scene, id).map_err(js_error)?;
        Ok(body.to_string())
    }

    #[cfg(all(
        feature = "scene-inspector",
        any(feature = "physics-2d", feature = "physics-3d")
    ))]
    pub fn inspector_edit_body(
        &mut self,
        scene: &str,
        id: &str,
        edit: &str,
    ) -> Result<(), JsError> {
        let edit = serde_json::from_str(edit)?;
        self.game
            .inspector_edit_body(scene, id, edit)
            .map_err(js_error)
    }

    pub fn render_stats(&self) -> String {
        let assets = self.renderer.gpu_assets();
        let (tiles, sprite_upload, sprite_draws) = self
            .renderer
            .sprites
            .as_ref()
            .map_or((0, 0, 0), sprites::Batch::stats);
        serde_json::json!({
            "memory":self.game.memory(),
            "renderingTier":self.renderer.tier,
            "gpuAssets":assets,
            "gpuAssetBytes":assets.bytes(),
            "gpuTargetBytes":self.renderer.target_bytes(),
            "spriteTextureFormat":if self.renderer.compressed_sprite.is_some() {"bc3-srgb"} else {"rgba8-srgb"},
            "residentBytes":self.game.assets.resident_bytes(),
            "transferBytes":self.game.project.transfer_bytes(),
            "triangles":self.renderer.submitted_triangles(),
            "tileCount":tiles,
            "spriteUploadBytes":sprite_upload,
            "spriteDrawCalls":sprite_draws,
            "meshDrawCalls":self.renderer.mesh_draw_calls,
            "meshInstances":self.renderer.mesh_instances,
            "instanceUploadBytes":self.renderer.instance_upload_bytes,
            "skinUploadBytes":self.renderer.skin_upload_bytes,
            "presentationPool":self.game.presentation_pool_stats(),
            "scene":self.game.frame.scene,
        })
        .to_string()
    }

    /// The most bytes of decoded samples that the page may hold.
    pub fn audio_limit(&self) -> f64 {
        self.game.memory_limits().audio as f64
    }

    pub fn track_audio(&mut self, bytes: f64) {
        self.game.assets.track_audio(bytes as u64);
    }

    /// The page dropped a sound because the audio budget is full.
    pub fn audio_overflow(&mut self) {
        self.game.pool_overflow(rgine_runtime::Pool::Audio);
    }

    pub fn payload(&self, id: &str) -> Option<Vec<u8>> {
        self.game.assets.payload(id).map(|bytes| bytes.to_vec())
    }

    /// Width and height in little-endian order, then the RGBA pixels of a loaded
    /// image, for a HUD that the browser draws.
    pub fn hud_image(&self, id: &str) -> Option<Vec<u8>> {
        let image = self.game.assets.image(id)?;
        let mut bytes = Vec::with_capacity(8 + image.rgba.len());
        bytes.extend(image.width.to_le_bytes());
        bytes.extend(image.height.to_le_bytes());
        bytes.extend(&image.rgba);
        Some(bytes)
    }

    pub fn sprite_texture_path(&self) -> Option<String> {
        if !self
            .renderer
            .device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        {
            return None;
        }
        let scene = &self.game.project.scenes[&self.game.frame.scene];
        let id = scene.atlas.as_ref()?;
        let image = self.game.assets.image(id)?;
        // WebGPU requires block-aligned base texture dimensions.
        if !image.width.is_multiple_of(4) || !image.height.is_multiple_of(4) {
            return None;
        }
        Some(self.game.project.manifest.assets[id].path.clone())
    }

    pub fn supply_sprite_texture(
        &mut self,
        path: &str,
        digest: &str,
        bytes: &[u8],
    ) -> Result<(), JsError> {
        if self.sprite_texture_path().as_deref() != Some(path) {
            return Ok(());
        }
        let checked = (|| -> Result<Vec<u8>> {
            anyhow::ensure!(
                blake3::hash(bytes).to_hex().as_str() == digest,
                "sprite texture digest mismatch"
            );
            let scene = &self.game.project.scenes[&self.game.frame.scene];
            let image = self
                .game
                .assets
                .image(scene.atlas.as_ref().unwrap())
                .unwrap();
            let word =
                |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            let qword =
                |offset: usize| u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
            let needed = u64::from(image.width) * u64::from(image.height);
            anyhow::ensure!(
                bytes.len() >= 104
                    && bytes.starts_with(b"\xABKTX 20\xBB\r\n\x1A\n")
                    && [
                        word(12),
                        word(16),
                        word(20),
                        word(24),
                        word(28),
                        word(32),
                        word(36),
                        word(40),
                        word(44)
                    ] == [138, 1, image.width, image.height, 0, 0, 1, 1, 0]
                    && qword(88) == needed
                    && qword(96) == needed,
                "invalid BC3 sprite texture"
            );
            let start = usize::try_from(qword(80))?;
            anyhow::ensure!(
                start >= 104
                    && start.is_multiple_of(16)
                    && start.checked_add(usize::try_from(needed)?) == Some(bytes.len()),
                "invalid BC3 sprite texture level"
            );
            Ok(bytes[start..].to_vec())
        })()
        .map_err(js_error)?;
        self.renderer.compressed_sprite = Some(sprites::Compressed {
            path: path.into(),
            blocks: checked,
        });
        self.renderer.drop_sprites();
        Ok(())
    }

    pub fn supply(&mut self, files: js_sys::Map) -> Result<(), JsError> {
        supply(&mut self.game.project, &files).map_err(js_error)
    }

    pub fn supply_decoded(&mut self, files: js_sys::Map) -> Result<(), JsError> {
        decode::supply(&mut self.game.project, &files)
    }

    /// Sources that the scene's preload list waits for.
    pub fn preload_request(&self) -> Vec<String> {
        self.game
            .preload_request()
            .map(<[String]>::to_vec)
            .unwrap_or_default()
    }

    /// Hand over a preload while no tick waits for assets, or say why it failed.
    pub fn finish_preload(
        &mut self,
        paths: Vec<String>,
        files: js_sys::Map,
        decoded: js_sys::Map,
        failure: Option<String>,
    ) -> Result<(), JsError> {
        let result = match failure {
            Some(failure) => Err(anyhow::anyhow!(failure)),
            None => supply(&mut self.game.project, &files),
        };
        if result.is_ok() {
            decode::supply(&mut self.game.project, &decoded)?;
        }
        self.game.finish_preload(&paths, result);
        Ok(())
    }

    pub fn cancel_transfers(&mut self) {
        self.game.project.discard_transfers();
    }

    pub fn reload(
        &mut self,
        changed: js_sys::Map,
        index: &str,
        decoded: Option<js_sys::Map>,
    ) -> Result<(), JsValue> {
        let candidate = read_project(&changed, Some(&self.game.project), index, decoded)?;
        let (old, new) = (&self.game.project.manifest, &candidate.manifest);
        let inputs = (old.actions != new.actions || old.input != new.input)
            .then(|| InputMapper::new(new, Some(CookTarget::Web)))
            .transpose()
            .map_err(js_error)?;
        self.game.reload(candidate).map_err(load_error)?;
        if let Some(mut inputs) = inputs {
            // Changes that no longer fit the project are dropped.
            let _ = inputs.restore(PREFERENCES, &self.inputs.preferences());
            self.inputs = inputs;
        }
        self.hud_scene.clear();
        self.hud_router.clear();
        if self.renderer.compressed_sprite.take().is_some() {
            self.renderer.drop_sprites();
        }
        Ok(())
    }

    pub fn input_key(&mut self, code: &str, text: &str, down: bool, repeat: bool) -> bool {
        self.inputs.key(code, text, down, repeat)
    }

    pub fn input_mouse(&mut self, button: u8, down: bool) -> bool {
        self.inputs.mouse(button, down)
    }

    pub fn input_gamepads(&mut self, connected: &str) -> Result<(), JsError> {
        let connected: Vec<BrowserPad> = serde_json::from_str(connected)?;
        let pads = connected.into_iter().map(|pad| Gamepad {
            id: pad.index,
            name: pad.id,
            standard: pad.standard,
            buttons: (0..256).zip(pad.buttons).collect(),
            axes: (0..256).zip(pad.axes).collect(),
        });
        self.inputs.gamepads(pads.collect());
        Ok(())
    }

    /// A HUD button or a tap on the game.
    pub fn input_action(&mut self, action: &str) {
        self.inputs.touch_action(action);
    }

    pub fn input_clear(&mut self) {
        self.inputs.clear();
    }

    /// Controls of the next tick, with movement and look from the page.
    pub fn input_take(&mut self, movement: &[f32], look: &[f32]) -> Result<String, JsError> {
        let pair = |values: &[f32]| values.try_into().unwrap_or_default();
        self.inputs.touch_axes(pair(movement), pair(look));
        Ok(serde_json::to_string(&self.inputs.take())?)
    }

    pub fn input_prompt(&self, player: u8, control: &str) -> Option<String> {
        self.inputs.prompt(player, control)
    }

    pub fn controls_open(&mut self, open: bool) {
        self.inputs.set_menu_open(open);
    }

    pub fn controls_report(&self) -> Result<String, JsError> {
        Ok(serde_json::to_string(&self.inputs.report())?)
    }

    /// Controller steps in the menu since the last call.
    pub fn controls_steps(&mut self) -> Result<String, JsError> {
        Ok(serde_json::to_string(&self.inputs.take_steps())?)
    }

    pub fn controls_capture(
        &mut self,
        player: u8,
        channel: &str,
        class: &str,
    ) -> Result<(), JsError> {
        self.inputs
            .begin_capture(player, channel, device_class(class)?)
            .map_err(js_error)
    }

    pub fn controls_cancel(&mut self) {
        self.inputs.cancel_capture();
    }

    pub fn controls_unbind(
        &mut self,
        player: u8,
        channel: &str,
        class: &str,
    ) -> Result<(), JsError> {
        self.inputs
            .unbind(player, channel, device_class(class)?)
            .map_err(js_error)
    }

    pub fn controls_reset(&mut self) {
        self.inputs.reset();
    }

    /// Changes to save, or nothing when no mapping changed since the last call.
    pub fn controls_changes(&mut self) -> Option<String> {
        self.inputs
            .take_changed()
            .then(|| self.inputs.preferences().to_string())
    }

    pub fn controls_restore(&mut self, version: u32, saved: &str) -> Result<(), JsError> {
        let saved = serde_json::from_str(saved)?;
        self.inputs.restore(version, &saved).map_err(js_error)
    }

    pub fn step(&mut self, serialized: &str) -> Result<(), JsValue> {
        let mut input: Input = serde_json::from_str(serialized).map_err(JsError::from)?;
        if input.locale.is_none() && self.locale_changed {
            input.locale = Some(self.hud_locale.clone());
        }
        self.game.step(&input).map_err(load_error)?;
        // A tick that waits for content is retried with the same locale.
        self.locale_changed = false;
        Ok(())
    }

    /// Show a moment between the last two ticks, from 0 to 1.
    pub fn show_between(&mut self, moment: f32) {
        self.game.show_between(moment);
    }

    pub fn draw(&mut self, width: u32, height: u32) -> Result<(), JsValue> {
        self.try_draw(width, height).map_err(load_error)
    }
}

impl Player {
    fn try_draw(&mut self, width: u32, height: u32) -> Result<()> {
        self.renderer.check_device()?;
        if width == 0 || height == 0 {
            return Ok(());
        }
        if self.config.width != width || self.config.height != height {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.renderer.device, &self.config);
        }
        self.sync_hud()?;
        let image = self
            .surface
            .get_current_texture()
            .map_err(|error| Defect::new(Defect::GRAPHICS, error.to_string()))?;
        let slot = self.timer.as_mut().and_then(GpuTimer::reserve);
        let view = image.texture.create_view(&Default::default());
        let mut encoder =
            self.renderer
                .draw(&self.game, &view, [width, height], slot.map(|_| 0..2))?;
        if self.canvas_ui {
            let viewport = Viewport {
                width,
                height,
                insets: self.hud_insets,
            };
            let hud = self.hud.as_ref().unwrap().layout_localized(
                viewport,
                self.game
                    .project
                    .manifest
                    .hud_scale(viewport, self.hud_scale),
                self.game.frame.hud_values(),
                self.game.project.manifest.localization.as_ref(),
                Some(&self.hud_locale),
                Some(&self.inputs),
            )?;
            self.ui.draw(
                &self.renderer.device,
                &self.renderer.queue,
                &mut encoder,
                &view,
                &hud,
                [width, height],
                Some(&self.game),
            )?;
        } else {
            self.ui.release();
        }
        if let (Some(timer), Some(index)) = (&mut self.timer, slot) {
            timer.submit(index, &self.renderer, encoder);
        } else {
            self.renderer.queue.submit([encoder.finish()]);
        }
        self.renderer.frame_submitted();
        self.game
            .assets
            .track_gpu(self.ui.report(self.renderer.gpu_work()));
        image.present();
        Ok(())
    }
}

impl Player {
    fn sync_hud(&mut self) -> Result<()> {
        if self.hud_scene == self.game.frame.scene {
            return Ok(());
        }
        self.hud_router.clear();
        self.hud = scene_hud(&self.game)?;
        if let Some(localization) = self.game.project.manifest.localization.as_ref() {
            if !localization.locales.contains_key(&self.hud_locale) {
                self.hud_locale.clone_from(&localization.default);
            }
        } else {
            self.hud_locale.clear();
        }
        self.canvas_ui = self.hud.as_ref().is_some_and(|hud| {
            hud.canvas_ready()
                && hud.canvas_locale_ready(
                    self.game.project.manifest.localization.as_ref(),
                    &self.hud_locale,
                )
        });
        self.hud_scene.clone_from(&self.game.frame.scene);
        Ok(())
    }
}

fn js_error(error: anyhow::Error) -> JsError {
    JsError::new(&format!("{error:#}"))
}
