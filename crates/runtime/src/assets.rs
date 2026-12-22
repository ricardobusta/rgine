use crate::{Project, Scene, dependencies, project::valid_id, script::Changes};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

/// A cooked triangle list. RGM1 stores xyz and linear RGB. RGM2 adds UV.
pub struct Mesh {
    pub has_uv: bool,
    pub vertices: Vec<[f32; 8]>,
}

impl Mesh {
    fn layout(bytes: &[u8]) -> Result<(&[u8], usize, bool)> {
        let (body, stride, legacy) = if let Some(body) = bytes.strip_prefix(b"RGM1") {
            (body, 24, true)
        } else if let Some(body) = bytes.strip_prefix(b"RGM2") {
            (body, 32, false)
        } else {
            anyhow::bail!("missing RGM1 or RGM2 header")
        };
        ensure!(
            !body.is_empty() && body.len().is_multiple_of(stride * 3),
            "incomplete triangles"
        );
        Ok((body, stride, legacy))
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let (body, stride, legacy) = Self::layout(bytes)?;
        let mut vertices = Vec::with_capacity(body.len() / stride);
        for record in body.chunks_exact(stride) {
            let mut v = [0.; 8];
            for (dst, bytes) in v
                .iter_mut()
                .take(if legacy { 6 } else { 8 })
                .zip(record.as_chunks::<4>().0)
            {
                *dst = f32::from_le_bytes(*bytes);
            }
            vertices.push(v);
        }
        Self::validate_vertices(&vertices, legacy)?;
        Ok(Self {
            vertices,
            has_uv: !legacy,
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
        let (body, stride, _) = Self::layout(bytes)?;
        Ok(body.len() / stride)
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
            Self::Mesh(data) => data.vertices.len() * 32,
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
                let (body, stride, legacy) = Mesh::layout(source)?;
                ensure!(
                    body.len() / stride == vertices.len(),
                    "invalid decoded mesh for {path}"
                );
                Mesh::validate_vertices(&vertices, legacy)?;
                Resident::Mesh(Arc::new(Mesh {
                    vertices,
                    has_uv: !legacy,
                }))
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
    owners: BTreeMap<String, Vec<String>>,
    roots: BTreeMap<String, Vec<String>>,
    live: BTreeMap<String, Resident>,
    retiring: Vec<(u64, Resident)>,
    submitted: u64,
    completed: u64,
    peak_bytes: u64,
    staging: bool,
}

impl Residency {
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
        let limit = project.manifest.asset_budget_bytes.unwrap_or(u64::MAX);
        ensure!(
            footprint <= limit,
            "asset budget exceeded: {footprint} live or retiring bytes, limit {limit}"
        );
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
                if let Some(scene) = project
                    .scenes
                    .values()
                    .find(|scene| scene.atlas.as_ref() == Some(id))
                {
                    let grid = project.manifest.assets[id].sprite_grid.unwrap_or([w, h]);
                    ensure!(
                        w <= grid[0] && h <= grid[1] && grid == scene.atlas_size,
                        "invalid atlas dimensions for {path}"
                    );
                }
                ensure!(
                    w <= 8192 && h <= 8192,
                    "invalid image dimensions for {path}"
                );
                u64::from(w) * u64::from(h) * 4
            } else if path.ends_with(".rgm") {
                let (body, stride, _) = Mesh::layout(source).with_context(|| path.clone())?;
                (body.len() / stride) as u64 * 32
            } else {
                source.len() as u64
            };
            footprint += expected;
            ensure!(
                footprint <= limit,
                "asset budget exceeded loading {id} for {owner}: {footprint} bytes, limit {limit}"
            );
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
        if !decode.is_empty() {
            decode.sort();
            decode.dedup();
            return Err(DecodeRequest(decode).into());
        }
        self.peak_bytes = self.peak_bytes.max(footprint);
        self.live.extend(loaded);
        self.roots.insert(owner.into(), roots.to_vec());
        self.owners.insert(owner.to_owned(), ids);
        self.release_unused();
        Ok(())
    }

    pub fn release(&mut self, owner: &str) {
        self.roots.remove(owner);
        self.owners.remove(owner);
        self.release_unused();
    }

    pub fn payload(&self, id: &str) -> Option<&[u8]> {
        match self.live.get(id)? {
            Resident::Bytes(data) => Some(data),
            _ => None,
        }
    }

    pub(crate) fn has_sound(&self) -> bool {
        self.owners.contains_key("sound")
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
            self.release(&format!("retain/{tag}"));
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
        for (tag, id) in &change.retain {
            ensure!(valid_id(tag), "invalid retention tag {tag}");
            ensure!(
                scene.required.contains(id) || scene.streamed.contains(id),
                "undeclared retained asset {id}"
            );
            self.acquire(project, &format!("retain/{tag}"), std::slice::from_ref(id))?;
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
        if let Some(ids) = self.roots.get("stream")
            && (change.stream.is_some() || ids.iter().any(|id| !scene.streamed.contains(id)))
        {
            next.release("stream");
        }
        for tag in change.release.iter().chain(change.retain.keys()) {
            next.release(&format!("retain/{tag}"));
        }
        next.acquire(project, "scene", &scene.required)?;
        for (owner, roots) in &self.roots {
            if owner != "scene" && next.roots.contains_key(owner) {
                next.acquire(project, owner, roots)?;
            }
        }
        next.apply_script(project, scene, change)?;
        Ok(next.commit())
    }

    fn release_unused(&mut self) {
        self.live.retain(|id, bytes| {
            if self
                .owners
                .values()
                .any(|ids| ids.binary_search(id).is_ok())
            {
                return true;
            }
            if self.staging || self.submitted > self.completed {
                self.retiring.push((self.submitted, bytes.clone()));
            }
            false
        });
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

    fn pending_bytes(&self) -> u64 {
        self.retiring
            .iter()
            .map(|(_, resource)| resource.len() as u64)
            .sum()
    }

    pub fn report(&self) -> Value {
        let retained = self
            .live
            .iter()
            .filter(|(id, _)| {
                self.owners.iter().any(|(owner, ids)| {
                    owner.starts_with("retain/") && ids.binary_search(id).is_ok()
                })
            })
            .map(|(_, v)| v.len() as u64)
            .sum::<u64>();
        json!({"owners":self.owners,"live":self.live.len(),
            "peakBytes":self.peak_bytes,"retainedBytes":retained,
            "residentBytes":self.resident_bytes(),
            "pendingBytes":self.pending_bytes()})
    }
}
