use crate::{Project, Scene, dependencies, project::valid_id, script::Changes};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// A cooked triangle list. RGM1 stores xyz and linear RGB, RGM2 adds UV,
/// and RGM3 adds material sections, normals, and handed tangents.
pub struct Mesh {
    pub has_uv: bool,
    pub vertices: Vec<[f32; 8]>,
    pub normals: Vec<[f32; 3]>,
    pub tangents: Vec<[f32; 4]>,
    pub sections: Vec<MeshSection>,
}

pub struct MeshSection {
    pub material_id: u32,
    pub vertices: std::ops::Range<usize>,
}

impl Mesh {
    fn layout(bytes: &[u8]) -> Result<(&[u8], usize, bool, Vec<MeshSection>)> {
        let (body, stride, legacy, sections) = if let Some(body) = bytes.strip_prefix(b"RGM1") {
            (body, 24, true, Vec::new())
        } else if let Some(body) = bytes.strip_prefix(b"RGM2") {
            (body, 32, false, Vec::new())
        } else if let Some(body) = bytes.strip_prefix(b"RGM3") {
            ensure!(body.len() >= 4, "RGM3 section count is missing");
            let count = u32::from_le_bytes(body[..4].try_into()?) as usize;
            ensure!(
                (1..=4096).contains(&count),
                "RGM3 section count must be 1..4096"
            );
            let table_len = count
                .checked_mul(8)
                .context("RGM3 section table is too large")?;
            ensure!(
                body.len() >= 4 + table_len,
                "RGM3 section table is incomplete"
            );
            let mut sections = Vec::with_capacity(count);
            let mut first = 0_usize;
            for entry in body[4..4 + table_len].as_chunks::<8>().0 {
                let material_id = u32::from_le_bytes(entry[..4].try_into()?);
                let triangles = u32::from_le_bytes(entry[4..].try_into()?) as usize;
                ensure!(triangles > 0, "RGM3 section has no triangles");
                let end = first
                    .checked_add(
                        triangles
                            .checked_mul(3)
                            .context("RGM3 vertex count overflow")?,
                    )
                    .context("RGM3 vertex count overflow")?;
                sections.push(MeshSection {
                    material_id,
                    vertices: first..end,
                });
                first = end;
            }
            let payload = &body[4 + table_len..];
            ensure!(
                first.checked_mul(60) == Some(payload.len()),
                "RGM3 vertex payload does not match its sections"
            );
            (payload, 60, false, sections)
        } else {
            anyhow::bail!("missing RGM1, RGM2 or RGM3 header")
        };
        ensure!(
            !body.is_empty() && body.len().is_multiple_of(stride * 3),
            "incomplete triangles"
        );
        Ok((body, stride, legacy, sections))
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let (body, stride, legacy, sections) = Self::layout(bytes)?;
        let mut vertices = Vec::with_capacity(body.len() / stride);
        let mut normals = Vec::new();
        let mut tangents = Vec::new();
        for record in body.chunks_exact(stride) {
            let mut v = [0.; 8];
            for (dst, bytes) in v
                .iter_mut()
                .take(if legacy { 6 } else { 8 })
                .zip(record[..if legacy { 24 } else { 32 }].as_chunks::<4>().0)
            {
                *dst = f32::from_le_bytes(*bytes);
            }
            vertices.push(v);
            if stride == 60 {
                let mut normal = [0.; 3];
                let mut tangent = [0.; 4];
                for (value, bytes) in normal.iter_mut().zip(record[32..44].as_chunks::<4>().0) {
                    *value = f32::from_le_bytes(*bytes);
                }
                for (value, bytes) in tangent.iter_mut().zip(record[44..60].as_chunks::<4>().0) {
                    *value = f32::from_le_bytes(*bytes);
                }
                ensure!(
                    normal.iter().all(|v| v.is_finite())
                        && tangent.iter().all(|v| v.is_finite())
                        && normal.iter().map(|v| v * v).sum::<f32>() > 0.25
                        && tangent[..3].iter().map(|v| v * v).sum::<f32>() > 0.25
                        && matches!(tangent[3], -1.0 | 1.0),
                    "invalid RGM3 normal or tangent"
                );
                normals.push(normal);
                tangents.push(tangent);
            }
        }
        Self::validate_vertices(&vertices, legacy)?;
        Ok(Self {
            vertices,
            has_uv: !legacy,
            normals,
            tangents,
            sections,
        })
    }

    fn validate_vertices(vertices: &[[f32; 8]], legacy: bool) -> Result<()> {
        ensure!(
            vertices.iter().all(|v| {
                v.iter().all(|x| x.is_finite())
                    && v[3..6].iter().all(|x| *x >= 0.0)
                    && v[6..].iter().all(|x| (0.0..=1.0).contains(x))
                    && (!legacy || v[6..] == [0., 0.])
            }),
            "invalid mesh vertex"
        );
        Ok(())
    }

    pub(crate) fn vertex_count(bytes: &[u8]) -> Result<usize> {
        let (body, stride, _, _) = Self::layout(bytes)?;
        Ok(body.len() / stride)
    }

    fn expected_bytes(bytes: &[u8]) -> Result<usize> {
        let (body, stride, _, sections) = Self::layout(bytes)?;
        Ok(body.len() / stride * (if stride == 60 { 60 } else { 32 })
            + sections.len() * std::mem::size_of::<MeshSection>())
    }

    fn resident_bytes(&self) -> usize {
        self.vertices.len() * 32
            + self.normals.len() * 12
            + self.tangents.len() * 16
            + self.sections.len() * std::mem::size_of::<MeshSection>()
    }
}

#[derive(Clone)]
pub(crate) enum Resident {
    Mesh(Arc<Mesh>),
    Image(Arc<Image>),
    Bytes(Arc<[u8]>),
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info()?;
        let (width, height) = reader.info().size();
        ensure!(
            width <= 8192 && height <= 8192 && reader.info().animation_control.is_none(),
            "expected a static PNG up to 8192 pixels per side"
        );
        let mut data = vec![0; reader.output_buffer_size().context("image too large")?];
        let frame = reader.next_frame(&mut data)?;
        let rgba = match frame.color_type {
            png::ColorType::Rgba => data,
            png::ColorType::Rgb => data
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => data
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Grayscale => data.into_iter().flat_map(|v| [v, v, v, 255]).collect(),
            png::ColorType::Indexed => anyhow::bail!("unexpanded palette"),
        };
        Ok(Self {
            width,
            height,
            rgba,
        })
    }
}

impl Resident {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Mesh(data) => data.resident_bytes(),
            Self::Image(data) => data.rgba.len(),
            Self::Bytes(data) => data.len(),
        }
    }
}

/// The attempted tick has not committed. A host can supply the checked payloads
/// and retry the same input, or cancel and leave the previous scene active.
#[derive(Debug)]
pub struct AssetRequest(pub Vec<String>);

impl std::fmt::Display for AssetRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "missing asset sources: {}", self.0.join(", "))
    }
}

impl std::error::Error for AssetRequest {}

/// A host with a background decoder can suspend the candidate activation
/// after digest verification and budget admission, then retry the same input.
#[derive(Debug)]
pub struct DecodeRequest(pub Vec<String>);

impl std::fmt::Display for DecodeRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "waiting for decoded media: {}", self.0.join(", "))
    }
}

impl std::error::Error for DecodeRequest {}

/// A lease does not fit the CPU budget. The session may drop evictable assets
/// that nothing uses and retry the same input.
#[derive(Debug)]
pub struct BudgetExceeded {
    owner: String,
    /// The first asset that does not fit. None when the budget was already full.
    asset: Option<String>,
    footprint: u64,
    limit: u64,
    /// Assets of the rejected lease.
    wanted: Vec<String>,
}

impl std::fmt::Display for BudgetExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            owner,
            footprint,
            limit,
            ..
        } = self;
        match &self.asset {
            Some(id) => write!(
                f,
                "asset budget exceeded loading {id} for {owner}: {footprint} bytes, limit {limit}"
            ),
            None => write!(
                f,
                "asset budget exceeded: {footprint} live or retiring bytes, limit {limit}"
            ),
        }
    }
}

impl std::error::Error for BudgetExceeded {}

/// When a retained asset leaves memory. A release of its tag always ends it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Retention {
    /// Scene changes that the asset still outlives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenes: Option<u32>,
    /// Drop the asset when another one needs its space.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub evictable: bool,
}

#[derive(Clone)]
struct Lease {
    roots: Vec<String>,
    /// The roots and their dependencies, sorted.
    ids: Vec<String>,
    until: Retention,
}

const PRELOAD: &str = "preload/";
const RETAIN: &str = "retain/";

impl Project {
    pub fn defer_decoding(&mut self) {
        self.decoded.get_or_insert_with(BTreeMap::new);
    }

    /// Validate background decoder output against the verified source before
    /// admitting it. Derive dimensions and vertex layout from that source.
    pub fn supply_decoded(&mut self, path: &str, digest: &str, media: DecodedMedia) -> Result<()> {
        let source = self
            .sources
            .get(path)
            .context("no source for decoded media")?;
        ensure!(
            self.is_deferred(path) && self.source_hash(path).to_hex().as_str() == digest,
            "stale decoded media for {path}"
        );
        let asset = match media {
            DecodedMedia::Pixels(rgba) if path.ends_with(".png") => {
                let reader = png::Decoder::new(std::io::Cursor::new(source)).read_info()?;
                let (width, height) = reader.info().size();
                ensure!(
                    width <= 8192
                        && height <= 8192
                        && reader.info().animation_control.is_none()
                        && rgba.len() == width as usize * height as usize * 4,
                    "invalid decoded PNG for {path}"
                );
                Resident::Image(Arc::new(Image {
                    width,
                    height,
                    rgba,
                }))
            }
            DecodedMedia::Vertices(vertices) if path.ends_with(".rgm") => {
                let (body, stride, legacy, _) = Mesh::layout(source)?;
                ensure!(
                    body.len() / stride == vertices.len(),
                    "invalid decoded mesh for {path}"
                );
                Mesh::validate_vertices(&vertices, legacy)?;
                let mesh = if stride == 60 {
                    let mut mesh = Mesh::decode(source)?;
                    ensure!(mesh.vertices == vertices, "invalid decoded mesh for {path}");
                    mesh.vertices = vertices;
                    mesh
                } else {
                    Mesh {
                        vertices,
                        has_uv: !legacy,
                        normals: Vec::new(),
                        tangents: Vec::new(),
                        sections: Vec::new(),
                    }
                };
                Resident::Mesh(Arc::new(mesh))
            }
            _ => anyhow::bail!("unexpected decoded media type for {path}"),
        };
        self.decoded
            .as_mut()
            .context("background decoding disabled")?
            .insert(path.to_owned(), asset);
        Ok(())
    }
}

pub enum DecodedMedia {
    Pixels(Vec<u8>),
    Vertices(Vec<[f32; 8]>),
}

impl DecodedMedia {
    pub fn decode(path: &str, source: &[u8]) -> Result<(String, Self)> {
        let media = Self::decode_verified(path, source)?;
        Ok((blake3::hash(source).to_hex().to_string(), media))
    }

    pub(crate) fn decode_verified(path: &str, source: &[u8]) -> Result<Self> {
        Ok(if path.ends_with(".png") {
            Self::Pixels(Image::decode(source)?.rgba)
        } else if path.ends_with(".rgm") {
            Self::Vertices(Mesh::decode(source)?.vertices)
        } else {
            anyhow::bail!("unsupported media for {path}")
        })
    }
}

#[derive(Clone, Default)]
pub struct Residency {
    leases: BTreeMap<String, Lease>,
    live: BTreeMap<String, Resident>,
    /// When a scene or script last used each live asset. Preloaded assets that
    /// nothing has used yet have no entry.
    used: BTreeMap<String, u64>,
    clock: u64,
    /// Preloads that did not fit or failed. The next scene tries its own again.
    skipped: BTreeSet<String>,
    retiring: Vec<(u64, Resident)>,
    submitted: u64,
    completed: u64,
    /// Highest total, and the same without assets that only a preload holds.
    /// Preloads arrive at a different tick on every device.
    peak_bytes: u64,
    script_peak: u64,
    staging: bool,
    pub(crate) host: crate::memory::HostMemory,
}

impl Residency {
    pub(crate) fn peak_bytes(&self) -> u64 {
        self.peak_bytes
    }

    // The active session still owns its old payloads until the candidate commits.
    // Temporarily charge them as retiring even when there is no pending GPU work.
    pub(crate) fn stage(&self) -> Self {
        let mut next = self.clone();
        next.staging = true;
        next
    }

    pub(crate) fn commit(mut self) -> Self {
        self.staging = false;
        self.complete(self.completed);
        self
    }

    pub fn acquire(&mut self, project: &Project, owner: &str, roots: &[String]) -> Result<()> {
        self.lease(project, owner, roots, Retention::default())
    }

    fn lease(
        &mut self,
        project: &Project,
        owner: &str,
        roots: &[String],
        until: Retention,
    ) -> Result<()> {
        ensure!(!owner.is_empty(), "asset owner required");
        let mut ids = Vec::new();
        for root in roots {
            ids.extend(dependencies(&project.manifest.assets, root)?);
        }
        ids.sort();
        ids.dedup();
        let mut missing = Vec::new();
        for id in &ids {
            let path = &project.manifest.assets[id].path;
            if !self.live.contains_key(id) && project.needs_transfer(path) {
                missing.push(path.clone());
            }
        }
        if !missing.is_empty() {
            missing.sort();
            missing.dedup();
            return Err(AssetRequest(missing).into());
        }
        let mut footprint = self.resident_bytes() + self.pending_bytes();
        let limit = project
            .manifest
            .memory_limits(crate::CookTarget::current())
            .cpu;
        let mut over = (footprint > limit).then_some(None);
        let mut loaded = Vec::new();
        let mut decode = Vec::new();
        for id in &ids {
            if self.live.contains_key(id) {
                continue;
            }
            let path = &project.manifest.assets[id].path;
            let source = &project.asset_source(path)?;
            let expected = if path.ends_with(".png") {
                let info = png::Decoder::new(std::io::Cursor::new(source))
                    .read_info()
                    .with_context(|| path.clone())?;
                let (w, h) = info.info().size();
                if let Some((_, size)) = project
                    .scenes
                    .values()
                    .flat_map(crate::Scene::sprite_sheets)
                    .find(|(name, _)| *name == id)
                {
                    let grid = project.manifest.assets[id].sprite_grid.unwrap_or([w, h]);
                    ensure!(
                        w <= grid[0]
                            && h <= grid[1]
                            && grid == size
                            && info.info().animation_control.is_none(),
                        "invalid atlas dimensions for {path}"
                    );
                }
                ensure!(
                    w <= 8192 && h <= 8192,
                    "invalid image dimensions for {path}"
                );
                u64::from(w) * u64::from(h) * 4
            } else if path.ends_with(".rgm") {
                Mesh::expected_bytes(source).with_context(|| path.clone())? as u64
            } else {
                source.len() as u64
            };
            footprint += expected;
            if footprint > limit {
                over.get_or_insert_with(|| Some(id.clone()));
                // Add up the rest, so one eviction makes room for all of it.
                continue;
            }
            let asset = if let Some(batch) = &project.decoded
                && project.is_deferred(path)
                && (path.ends_with(".rgm") || path.ends_with(".png"))
            {
                let Some(ready) = batch.get(path) else {
                    decode.push(path.clone());
                    continue;
                };
                ready.clone()
            } else if path.ends_with(".rgm") {
                Resident::Mesh(Arc::new(
                    Mesh::decode(source).with_context(|| path.clone())?,
                ))
            } else if path.ends_with(".png") {
                Resident::Image(Arc::new(
                    Image::decode(source).with_context(|| path.clone())?,
                ))
            } else {
                Resident::Bytes(source.clone())
            };
            loaded.push((id.clone(), asset));
        }
        if let Some(asset) = over {
            return Err(BudgetExceeded {
                owner: owner.to_owned(),
                asset,
                footprint,
                limit,
                wanted: ids,
            }
            .into());
        }
        if !decode.is_empty() {
            decode.sort();
            decode.dedup();
            return Err(DecodeRequest(decode).into());
        }
        self.live.extend(loaded);
        self.mark_used(owner);
        let lease = Lease {
            roots: roots.to_vec(),
            ids,
            until,
        };
        self.leases.insert(owner.to_owned(), lease);
        self.mark_used(owner);
        self.peak_bytes = self.peak_bytes.max(footprint);
        self.script_peak = self.script_peak.max(footprint - self.preloaded_bytes());
        self.release_unused();
        Ok(())
    }

    pub fn release(&mut self, owner: &str) {
        self.mark_used(owner);
        self.leases.remove(owner);
        self.release_unused();
    }

    /// An asset counts as used when its lease begins and until it ends.
    fn mark_used(&mut self, owner: &str) {
        if owner.starts_with(PRELOAD) {
            return;
        }
        if let Some(lease) = self.leases.get(owner) {
            self.clock += 1;
            for id in &lease.ids {
                self.used.insert(id.clone(), self.clock);
            }
        }
    }

    fn holders<'a>(&'a self, id: &'a str) -> impl Iterator<Item = (&'a str, &'a Lease)> {
        self.leases
            .iter()
            .filter(move |(_, lease)| lease.ids.binary_search_by(|held| (**held).cmp(id)).is_ok())
            .map(|(owner, lease)| (owner.as_str(), lease))
    }

    /// Whether every lease of an asset lets it go under pressure.
    fn is_evictable(&self, id: &str) -> bool {
        self.holders(id).all(|(_, lease)| lease.until.evictable)
    }

    fn only_preloaded(&self, id: &str) -> bool {
        self.holders(id)
            .all(|(owner, _)| owner.starts_with(PRELOAD))
    }

    fn sum_bytes(&self, include: impl Fn(&str) -> bool) -> u64 {
        self.live
            .iter()
            .filter(|(id, _)| include(id))
            .map(|(_, resource)| resource.len() as u64)
            .sum()
    }

    fn preloaded_bytes(&self) -> u64 {
        self.sum_bytes(|id| self.holders(id).next().is_some() && self.only_preloaded(id))
    }

    pub(crate) fn evictable_bytes(&self) -> u64 {
        self.sum_bytes(|id| self.is_evictable(id))
    }

    /// Make room after a rejected lease. Returns whether a retry can succeed.
    pub(crate) fn evict_for(&mut self, error: &anyhow::Error) -> bool {
        error
            .downcast_ref::<BudgetExceeded>()
            .is_some_and(|request| self.make_room(request))
    }

    /// Drop the least recently used evictable assets until the rejected lease
    /// fits. Keep them all when that is not enough. Preloads that nothing has
    /// used go first.
    fn make_room(&mut self, request: &BudgetExceeded) -> bool {
        let mut excess = request.footprint - request.limit;
        let mut idle: Vec<_> = self
            .live
            .iter()
            .filter(|(id, _)| request.wanted.binary_search(id).is_err() && self.is_evictable(id))
            .map(|(id, resource)| (self.used.get(id), id.clone(), resource.len() as u64))
            .collect();
        idle.sort();
        let mut dropped = BTreeSet::new();
        for (_, id, bytes) in idle {
            if excess == 0 {
                break;
            }
            excess = excess.saturating_sub(bytes);
            dropped.insert(id);
        }
        if excess > 0 {
            return false;
        }
        let skipped = &mut self.skipped;
        self.leases.retain(|owner, lease| {
            let keep = !lease.ids.iter().any(|id| dropped.contains(id));
            if !keep && let Some(id) = owner.strip_prefix(PRELOAD) {
                skipped.insert(id.to_owned());
            }
            keep
        });
        self.release_unused();
        true
    }

    /// Settle leases after a scene change, once the new scene holds its assets.
    pub(crate) fn select_lod(
        &mut self,
        project: &Project,
        scene: &Scene,
        levels: &BTreeMap<usize, usize>,
    ) -> Result<()> {
        let mut roots = Vec::new();
        for (&index, &level) in levels {
            let (mesh, frames) = scene.entities[index].components.mesh_family(level);
            roots.push(mesh.to_owned());
            roots.extend(frames.iter().cloned());
        }
        roots.sort_unstable();
        roots.dedup();
        if roots.is_empty() {
            self.release("lod");
        } else if self
            .leases
            .get("lod")
            .is_none_or(|lease| lease.roots != roots)
        {
            self.acquire(project, "lod", &roots)?;
        }
        Ok(())
    }

    pub(crate) fn change_scene(&mut self) {
        self.release("stream");
        let mut ended = Vec::new();
        for (owner, lease) in &mut self.leases {
            match &mut lease.until.scenes {
                Some(0) => ended.push(owner.clone()),
                Some(left) => *left -= 1,
                None => {}
            }
        }
        for owner in ended {
            self.release(&owner);
        }
        self.skipped.clear();
    }

    /// Drop preloads that a scene does not list.
    pub(crate) fn keep_preloads(&mut self, scene: &Scene) {
        self.leases.retain(|owner, _| {
            owner
                .strip_prefix(PRELOAD)
                .is_none_or(|id| scene.preload.iter().any(|listed| listed == id))
        });
        self.release_unused();
    }

    pub(crate) fn next_preload<'a>(&self, scene: &'a Scene) -> Option<&'a String> {
        scene.preload.iter().find(|id| {
            !self.skipped.contains(*id) && !self.leases.contains_key(&format!("{PRELOAD}{id}"))
        })
    }

    /// Hold an asset for a later scene. It never pushes another asset out.
    pub(crate) fn preload(&mut self, project: &Project, id: &String) -> Result<()> {
        let until = Retention {
            scenes: None,
            evictable: true,
        };
        self.lease(
            project,
            &format!("{PRELOAD}{id}"),
            std::slice::from_ref(id),
            until,
        )
    }

    pub(crate) fn skip_preload(&mut self, id: &str) {
        self.skipped.insert(id.to_owned());
    }

    pub fn payload(&self, id: &str) -> Option<&[u8]> {
        self.shared_payload(id).map(|data| &**data)
    }

    /// The same bytes, for a user that keeps them after the lease ends.
    pub fn shared_payload(&self, id: &str) -> Option<&Arc<[u8]>> {
        match self.live.get(id)? {
            Resident::Bytes(data) => Some(data),
            _ => None,
        }
    }

    pub(crate) fn has_sound(&self) -> bool {
        self.leases.contains_key("sound")
    }

    pub(crate) fn sound(
        &mut self,
        project: &Project,
        scene: &Scene,
        id: Option<&String>,
    ) -> Result<()> {
        if let Some(id) = id
            && !scene.required.contains(id)
        {
            self.acquire(project, "sound", std::slice::from_ref(id))?;
        } else if self.has_sound() {
            self.release("sound");
        }
        Ok(())
    }

    pub(crate) fn apply_script(
        &mut self,
        project: &Project,
        scene: &Scene,
        change: &Changes,
    ) -> Result<()> {
        for tag in &change.release {
            ensure!(
                valid_id(tag) && !change.retain.contains_key(tag),
                "invalid or conflicting release tag {tag}"
            );
            self.release(&format!("{RETAIN}{tag}"));
        }
        if let Some(ids) = &change.stream {
            for id in ids {
                ensure!(
                    scene.streamed.contains(id),
                    "undeclared streamed asset {id}"
                );
            }
            if ids.is_empty() {
                self.release("stream");
            } else {
                self.acquire(project, "stream", ids)?;
            }
        }
        for (tag, retained) in &change.retain {
            let id = &retained.asset;
            ensure!(valid_id(tag), "invalid retention tag {tag}");
            ensure!(
                scene.required.contains(id) || scene.streamed.contains(id),
                "undeclared retained asset {id}"
            );
            self.lease(
                project,
                &format!("{RETAIN}{tag}"),
                std::slice::from_ref(id),
                retained.until,
            )?;
        }
        Ok(())
    }

    pub fn mesh(&self, id: &str) -> Option<&Mesh> {
        match self.live.get(id)? {
            Resident::Mesh(data) => Some(data),
            _ => None,
        }
    }

    pub fn image(&self, id: &str) -> Option<&Image> {
        match self.live.get(id)? {
            Resident::Image(data) => Some(data),
            _ => None,
        }
    }

    pub(crate) fn reload(
        &self,
        previous: &Project,
        project: &Project,
        scene: &Scene,
        change: &Changes,
        levels: &BTreeMap<usize, usize>,
    ) -> Result<Self> {
        let mut next = self.stage();
        if next.has_sound() {
            next.release("sound");
        }
        // Preserve decoded resources across parameter changes. Rebuild leases
        // even for unchanged sources because dependency lists can change.
        next.live.retain(|id, resource| {
            let old = &previous.manifest.assets[id].path;
            if project.manifest.assets.get(id).is_some_and(|asset| {
                asset.path == *old && previous.source_hash(old) == project.source_hash(old)
            }) {
                return true;
            }
            next.retiring.push((self.submitted, resource.clone()));
            false
        });
        if let Some(lease) = self.leases.get("stream")
            && (change.stream.is_some()
                || lease.roots.iter().any(|id| !scene.streamed.contains(id)))
        {
            next.release("stream");
        }
        for tag in change.release.iter().chain(change.retain.keys()) {
            next.release(&format!("{RETAIN}{tag}"));
        }
        next.acquire(project, "scene", &scene.required)?;
        next.keep_preloads(scene);
        next.skipped.clear();
        for (owner, lease) in &self.leases {
            if owner == "scene" || owner == "lod" || !next.leases.contains_key(owner) {
                continue;
            }
            // Do not load changed content again for an asset that may go anyway.
            if lease.until.evictable && !next.holds_all(project, &lease.roots) {
                next.release(owner);
                continue;
            }
            next.lease(project, owner, &lease.roots, lease.until)?;
        }
        let had_lod = next.leases.remove("lod").is_some();
        next.select_lod(project, scene, levels)?;
        if had_lod {
            next.release_unused();
        }
        next.apply_script(project, scene, change)?;
        Ok(next.commit())
    }

    fn holds_all(&self, project: &Project, roots: &[String]) -> bool {
        roots.iter().all(|root| {
            dependencies(&project.manifest.assets, root)
                .is_ok_and(|ids| ids.iter().all(|id| self.live.contains_key(id)))
        })
    }

    fn release_unused(&mut self) {
        self.live.retain(|id, bytes| {
            if self
                .leases
                .values()
                .any(|lease| lease.ids.binary_search(id).is_ok())
            {
                return true;
            }
            if self.staging || self.submitted > self.completed {
                self.retiring.push((self.submitted, bytes.clone()));
            }
            false
        });
        self.used.retain(|id, _| self.live.contains_key(id));
    }

    pub fn submitted(&mut self) -> u64 {
        self.submitted += 1;
        self.submitted
    }

    pub fn complete(&mut self, fence: u64) {
        self.completed = self.completed.max(fence.min(self.submitted));
        self.retiring.retain(|(f, _)| *f > self.completed);
    }

    pub fn resident_bytes(&self) -> u64 {
        self.live
            .values()
            .map(|resource| resource.len() as u64)
            .sum()
    }

    pub(crate) fn pending_bytes(&self) -> u64 {
        self.retiring
            .iter()
            .map(|(_, resource)| resource.len() as u64)
            .sum()
    }

    /// Leases and bytes of scenes and scripts. `memory_report` covers preloads,
    /// which a device finishes at its own pace.
    pub fn report(&self) -> Value {
        let retained = |owner: &str| owner.starts_with(RETAIN);
        let leases = || {
            self.leases
                .iter()
                .filter(|(owner, _)| !owner.starts_with(PRELOAD))
        };
        let owners: BTreeMap<_, _> = leases().map(|(owner, lease)| (owner, &lease.ids)).collect();
        let mut report = json!({"owners":owners,
            "live":self.live.keys().filter(|id| !self.only_preloaded(id)).count(),
            "peakBytes":self.script_peak,
            "retainedBytes":self.sum_bytes(|id| self.holders(id).any(|(owner, _)| retained(owner))),
            "residentBytes":self.resident_bytes() - self.preloaded_bytes(),
            "pendingBytes":self.pending_bytes()});
        let until: BTreeMap<_, _> = leases()
            .filter(|(_, lease)| lease.until != Retention::default())
            .map(|(owner, lease)| (owner, lease.until))
            .collect();
        if !until.is_empty() {
            report["retention"] = json!(until);
        }
        report
    }
}
