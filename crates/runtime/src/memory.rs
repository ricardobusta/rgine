//! Memory limits of a target and what a scene needs from the GPU and mixer.
use crate::{CookTarget, MAX_MATERIAL_PARAMS, Manifest, MeshLod, Pbr, Project, Residency, Scene};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MIB: u64 = 1024 * 1024;

/// Bytes per vertex and per instance in the renderer's buffers.
pub const GPU_VERTEX_BYTES: u64 = 36;
pub const GPU_POSE_BYTES: u64 = 20;
const BOX_VERTICES: u64 = 36;
/// Decoded sounds hold two 32-bit samples per frame.
pub(crate) const AUDIO_FRAME_BYTES: u64 = 8;

/// Limits in bytes. Each kind of memory has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLimits {
    pub cpu: u64,
    pub gpu: u64,
    pub audio: u64,
}

impl MemoryLimits {
    /// Engine defaults for a project that sets no budget.
    pub const fn default_for(target: CookTarget) -> Self {
        let assets = match target {
            CookTarget::Web | CookTarget::Android | CookTarget::Ios => 256 * MIB,
            CookTarget::Windows | CookTarget::Macos | CookTarget::Linux => 1024 * MIB,
        };
        Self {
            cpu: assets,
            gpu: assets,
            audio: 128 * MIB,
        }
    }
}

impl CookTarget {
    /// The target this code runs on.
    pub const fn current() -> Self {
        if cfg!(target_arch = "wasm32") {
            Self::Web
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_os = "ios") {
            Self::Ios
        } else {
            Self::Linux
        }
    }
}

impl Manifest {
    /// The limits of a target: its own budget, then the project's, then the default.
    pub fn memory_limits(&self, target: CookTarget) -> MemoryLimits {
        let own = self.budgets.get(&target).cloned().unwrap_or_default();
        let default = MemoryLimits::default_for(target);
        let pick =
            |own: Option<u64>, shared: Option<u64>, default| own.or(shared).unwrap_or(default);
        MemoryLimits {
            cpu: pick(own.asset_budget_bytes, self.asset_budget_bytes, default.cpu),
            gpu: pick(own.gpu_budget_bytes, self.gpu_budget_bytes, default.gpu),
            audio: pick(
                own.audio_budget_bytes,
                self.audio_budget_bytes,
                default.audio,
            ),
        }
    }

    /// Write the limits of one target into a manifest that ships only to it.
    pub(crate) fn set_memory_limits(&mut self, limits: MemoryLimits) {
        self.asset_budget_bytes = Some(limits.cpu);
        self.gpu_budget_bytes = Some(limits.gpu);
        self.audio_budget_bytes = Some(limits.audio);
    }

    pub(crate) fn validate_memory(&self) -> Result<()> {
        let shared = [
            self.asset_budget_bytes,
            self.gpu_budget_bytes,
            self.audio_budget_bytes,
        ];
        let own = self.budgets.values().flat_map(|budget| {
            [
                budget.asset_budget_bytes,
                budget.gpu_budget_bytes,
                budget.audio_budget_bytes,
            ]
        });
        ensure!(
            shared.into_iter().chain(own).all(|limit| limit != Some(0)),
            "game.toml: memory budgets must be positive"
        );
        Ok(())
    }
}

/// Largest GPU payload of a scene with every entity shown: textures, mip
/// levels, geometry, instances and material parameters. Sprite vertices, render
/// targets and driver memory come on top.
pub fn scene_gpu_bytes(scene: &Scene, assets: &Residency) -> u64 {
    scene_gpu_bytes_for(scene, assets, None)
}

fn scene_gpu_bytes_for(scene: &Scene, assets: &Residency, frame: Option<&crate::Snapshot>) -> u64 {
    let pixels = |id: &Option<String>| id.as_deref().and_then(|id| assets.image(id));
    let mut bytes = scene
        .sprite_sheets()
        .filter_map(|(id, _)| assets.image(id))
        .map(|image| image.rgba.len() as u64)
        .sum::<u64>();
    bytes += pixels(&scene.sky_image).map_or(0, |image| image.rgba.len() as u64);
    if let Some(image) = pixels(&scene.material_atlas) {
        let levels =
            u32::from(scene.material_mips).min((image.width | image.height).trailing_zeros());
        bytes += (0..=levels)
            .map(|level| image.rgba.len() as u64 >> (2 * level))
            .sum::<u64>();
    }
    let vertices = |id: &str| assets.mesh(id).map_or(0, |mesh| mesh.vertices.len() as u64);
    let mut geometry = 0;
    let mut movable = 0;
    // Movable entities with one mesh and surface share its vertices.
    let mut shared = BTreeSet::new();
    let surface = |pbr: Option<Pbr>| {
        pbr.map(|pbr| [pbr.roughness, pbr.metallic, pbr.relief].map(f32::to_bits))
    };
    fn level_meshes(lod: &[MeshLod]) -> impl Iterator<Item = &str> {
        lod.iter().flat_map(|level| {
            std::iter::once(level.asset.as_str()).chain(level.frames.iter().map(String::as_str))
        })
    }
    for (index, entity) in scene.entities.iter().enumerate() {
        let parts = &entity.components;
        if parts.custom_material.is_some() {
            bytes += size_of::<[[f32; 4]; MAX_MATERIAL_PARAMS]>() as u64;
        }
        if !entity.movable {
            geometry += match &parts.asset {
                Some(id) => vertices(id),
                None if parts.bounds.is_some() && parts.color.is_some() => BOX_VERTICES,
                None => 0,
            };
            continue;
        }
        movable += 1;
        let skin = entity.skin.as_ref().map(|_| index);
        let mut count = |id| {
            if shared.insert((id, parts.material as u8, surface(parts.pbr), skin)) {
                geometry += vertices(id);
            }
        };
        if let Some(&level) = frame.and_then(|frame| frame.lod_levels.get(&index)) {
            let (mesh, frames) = parts.mesh_family(level);
            std::iter::once(mesh)
                .chain(frames.iter().map(String::as_str))
                .for_each(&mut count);
        } else {
            parts
                .asset
                .iter()
                .chain(&parts.frames)
                .map(String::as_str)
                .chain(level_meshes(&parts.lod))
                .for_each(&mut count);
        }
    }
    for crowd in scene.crowds.values() {
        movable += u64::from(crowd.count);
        for member in &crowd.members {
            for id in std::iter::once(member.asset.as_str())
                .chain(member.frames.iter().map(String::as_str))
                .chain(level_meshes(&member.lod))
            {
                let plain = crate::Material::default() as u8;
                if shared.insert((id, plain, surface(member.pbr), None)) {
                    geometry += vertices(id);
                }
            }
        }
    }
    if geometry > 0 {
        // Each camera picks its own levels of detail and has its own instances.
        let cameras = scene.views.len().max(1) as u64;
        bytes += geometry * GPU_VERTEX_BYTES + cameras * (movable + 1) * GPU_POSE_BYTES;
    }
    bytes
}

/// Check what a scene needs besides its CPU payloads before it activates.
pub(crate) fn admit_scene(
    project: &Project,
    scene: &Scene,
    assets: &Residency,
    frame: &crate::Snapshot,
) -> Result<()> {
    let limits = project.manifest.memory_limits(CookTarget::current());
    let gpu = scene_gpu_bytes_for(scene, assets, Some(frame));
    ensure!(
        gpu <= limits.gpu,
        "GPU budget exceeded: scene {} needs {gpu} bytes, limit {}",
        scene.id,
        limits.gpu
    );
    if let Some(music) = &scene.music
        && let Some(bytes) = assets.payload(&music.asset)
    {
        let track = crate::pcm::parse_wav(bytes, crate::pcm::MAX_WAV_FRAMES)
            .with_context(|| music.asset.clone())?;
        let decoded = track.frames as u64 * AUDIO_FRAME_BYTES;
        ensure!(
            decoded <= limits.audio,
            "audio budget exceeded: music {} of scene {} needs {decoded} bytes, limit {}",
            music.asset,
            scene.id,
            limits.audio
        );
    }
    Ok(())
}

/// GPU work of the renderer since the last report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuWork {
    /// Frames submitted since the renderer began, and how many of them ended.
    pub submitted: u64,
    pub completed: u64,
    /// Payload that the renderer holds now.
    pub live_bytes: u64,
    /// Payload it dropped since the last report. Submitted frames may still use it.
    pub retired_bytes: u64,
}

/// Memory outside the asset payloads, as the host reports it.
#[derive(Clone, Default)]
pub(crate) struct HostMemory {
    gpu: GpuWork,
    gpu_peak: u64,
    retiring: Vec<(u64, u64)>,
    audio: u64,
    audio_peak: u64,
}

impl HostMemory {
    pub fn track_gpu(&mut self, work: GpuWork) {
        if work.submitted < self.gpu.submitted {
            // A new renderer replaced the one that failed.
            self.retiring.clear();
        }
        if work.retired_bytes > 0 {
            self.retiring.push((work.submitted, work.retired_bytes));
        }
        self.retiring.retain(|(fence, _)| *fence > work.completed);
        self.gpu = work;
        self.gpu_peak = self.gpu_peak.max(work.live_bytes + self.gpu_pending());
    }

    fn gpu_pending(&self) -> u64 {
        self.retiring.iter().map(|(_, bytes)| bytes).sum()
    }

    pub fn track_audio(&mut self, bytes: u64) {
        self.audio = bytes;
        self.audio_peak = self.audio_peak.max(bytes);
    }
}

impl Residency {
    /// Take the renderer's report after a frame. Payload it dropped stays
    /// pending until the frames that used it end. This does not hold back CPU
    /// payloads, because the renderer copies them when it uploads.
    pub fn track_gpu(&mut self, work: GpuWork) {
        self.host.track_gpu(work);
    }

    /// Record the decoded samples that the mixer holds.
    pub fn track_audio(&mut self, bytes: u64) {
        self.host.track_audio(bytes);
    }

    /// Current, peak and pending bytes of each kind of memory with its limit.
    /// Hosts without a renderer or mixer report zero for those.
    pub fn memory_report(&self, limits: MemoryLimits) -> Value {
        let host = &self.host;
        json!({
            "cpu":{"bytes":self.resident_bytes(), "peakBytes":self.peak_bytes(),
                "pendingBytes":self.pending_bytes(), "evictableBytes":self.evictable_bytes(),
                "limitBytes":limits.cpu},
            "gpu":{"bytes":host.gpu.live_bytes, "peakBytes":host.gpu_peak,
                "pendingBytes":host.gpu_pending(), "limitBytes":limits.gpu,
                "submitted":host.gpu.submitted, "completed":host.gpu.completed},
            "audio":{"bytes":host.audio, "peakBytes":host.audio_peak,
                "limitBytes":limits.audio},
        })
    }
}
