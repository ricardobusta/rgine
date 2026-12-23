use super::*;
use std::sync::mpsc;

#[derive(Debug)]
pub struct AdapterUnavailable;

impl std::fmt::Display for AdapterUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no compatible graphics adapter is available")
    }
}

impl std::error::Error for AdapterUnavailable {}

/// Resolve completed batches of timestamp pairs. Normal rendering allocates no queries.
const BATCH_FRAMES: u32 = wgpu::QUERY_SET_MAX_QUERIES / 2;

pub struct Offscreen {
    pub(super) renderer: Renderer,
    view: wgpu::TextureView,
    size: [u32; 2],
    resolve: Option<wgpu::Buffer>,
    readback: Option<wgpu::Buffer>,
    pending: Option<std::ops::Range<u32>>,
    pub backend: String,
    pub adapter: String,
}

impl Offscreen {
    pub fn gpu_assets(&self) -> GpuAssets {
        self.renderer.gpu_assets()
    }

    pub fn mesh_draw_calls(&self) -> u32 {
        self.renderer.mesh_draw_calls
    }

    pub fn mesh_instances(&self) -> u32 {
        self.renderer.mesh_instances
    }

    pub fn instance_upload_bytes(&self) -> u64 {
        self.renderer.instance_upload_bytes
    }

    pub fn skin_upload_bytes(&self) -> u64 {
        self.renderer.skin_upload_bytes
    }

    pub fn timestamps_supported(&self) -> bool {
        self.readback.is_some()
    }

    pub fn new(frames: u32) -> Result<Self> {
        Self::with_size(frames, [1280, 720])
    }

    pub fn with_size(frames: u32, [width, height]: [u32; 2]) -> Result<Self> {
        anyhow::ensure!(
            (1..=4096).contains(&width) && (1..=4096).contains(&height),
            "profile dimensions out of bounds"
        );
        anyhow::ensure!((1..=100_000).contains(&frames), "invalid sample count");
        let instance = wgpu::Instance::default();
        let adapter = match pollster::block_on(instance.request_adapter(&Default::default())) {
            Ok(adapter) => adapter,
            Err(wgpu::RequestAdapterError::NotFound { .. }) => {
                return Err(AdapterUnavailable.into());
            }
            Err(error) => return Err(error.into()),
        };
        let info = adapter.get_info();
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = pollster::block_on(Renderer::new(&adapter, format, true))?;
        let device = &renderer.device;
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("offscreen profiling"),
                size,
                format,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut resolve = None;
        let mut readback = None;
        if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            renderer.timestamps = Some(device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("geometry"),
                ty: wgpu::QueryType::Timestamp,
                count: (frames * 2).min(wgpu::QUERY_SET_MAX_QUERIES),
            }));
            resolve = Some(device.create_buffer(&wgpu::BufferDescriptor {
                size: 16 * u64::from(frames.min(BATCH_FRAMES)),
                label: None,
                mapped_at_creation: false,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            }));
            readback = Some(device.create_buffer(&wgpu::BufferDescriptor {
                size: 16 * u64::from(frames),
                label: None,
                mapped_at_creation: false,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            }));
        }
        Ok(Self {
            renderer,
            view,
            size: [width, height],
            resolve,
            readback,
            pending: None,
            backend: format!("{:?}", info.backend),
            adapter: info.name,
        })
    }

    pub fn draw(
        &mut self,
        session: &Session,
        sample: Option<u32>,
    ) -> Result<(u32, std::time::Duration)> {
        let start = std::time::Instant::now();
        let r = &mut self.renderer;
        let query_range = sample.map(|index| {
            let first = index % BATCH_FRAMES * 2;
            first..first + 2
        });
        let encoder = r.draw(session, &self.view, self.size, query_range)?;
        r.queue.submit([encoder.finish()]);
        let elapsed = start.elapsed();
        let triangles = r.submitted_triangles();
        if let Some(index) = sample
            && r.timestamps.is_some()
        {
            self.pending = Some(index - index % BATCH_FRAMES..index + 1);
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|range| range.len() == BATCH_FRAMES as usize)
        {
            self.resolve_pending()?;
        }
        Ok((triangles, elapsed))
    }

    fn resolve_pending(&mut self) -> Result<()> {
        let r = &self.renderer;
        if let (Some(set), Some(resolve), Some(dest), Some(range)) =
            (&r.timestamps, &self.resolve, &self.readback, &self.pending)
        {
            // Metal can return zero fragment-end timestamps if resolved before
            // the last render command buffer completes. Wait once per batch.
            r.device.poll(wgpu::PollType::Wait)?;
            let count = range.end - range.start;
            let mut encoder = r.device.create_command_encoder(&Default::default());
            encoder.resolve_query_set(set, 0..count * 2, resolve, 0);
            encoder.copy_buffer_to_buffer(
                resolve,
                0,
                dest,
                16 * u64::from(range.start),
                16 * u64::from(count),
            );
            r.queue.submit([encoder.finish()]);
            self.pending = None;
        }
        Ok(())
    }

    pub fn finish(&mut self) -> Result<Vec<f64>> {
        self.resolve_pending()?;
        let r = &self.renderer;
        let Some(buffer) = &self.readback else {
            r.device.poll(wgpu::PollType::Wait)?;
            return Ok(vec![]);
        };
        let (tx, rx) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        r.device.poll(wgpu::PollType::Wait)?;
        rx.recv()??;
        let data = buffer.slice(..).get_mapped_range();
        let period = f64::from(r.queue.get_timestamp_period()) / 1_000_000.;
        let mut values = vec![];
        for &[begin, end] in bytemuck::cast_slice::<u8, [u64; 2]>(&data) {
            if begin != 0 && end != u64::MAX && end > begin {
                values.push((end - begin) as f64 * period);
            }
        }
        drop(data);
        buffer.unmap();
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgine_runtime::{Input, Project};
    use std::collections::BTreeMap;

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn visibility_changes_keep_the_scene_material_texture() -> Result<()> {
        let mut atlas = Vec::new();
        let mut encoder = png::Encoder::new(&mut atlas, 1024, 1024);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()?
            .write_image_data(&[200; 1024 * 1024 * 4])?;
        let files = BTreeMap::from([
            (
                "game.toml",
                br#"version = 1
name = "Visibility"
description = "Toggle a static entity"
entry = "room"
actions = ["toggle"]
[scenes]
room = "room.json"
[assets.atlas]
path = "atlas.png"
"#
                .to_vec(),
            ),
            (
                "room.json",
                br#"{"version":1,"id":"room","script":"room.rhai","material_atlas":"atlas",
                    "material_mips":4,"entities":[{"id":"crate","position":[0,0.5,-3],
                    "components":{"bounds":[1,1,1],"color":[255,0,0]}}]}"#
                    .to_vec(),
            ),
            (
                "room.rhai",
                br#"fn update(state, event) {
                    if event.phase == "enter" { state.shown = true; }
                    if "toggle" in event.input.actions { state.shown = !state.shown; }
                    #{state:state, active:#{"crate":state.shown}}
                }"#
                .to_vec(),
            ),
            ("atlas.png", atlas),
        ]);
        let mut game = Session::start(Project::read(|path| Ok(files[path].clone()))?, 1)?;
        let toggle = Input {
            actions: vec!["toggle".into()],
            ..Default::default()
        };
        let mut target = Offscreen::with_size(1, [64, 64])?;
        let shown = target.draw(&game, None)?.0;
        assert!(shown > 0);
        let texture = target.renderer.material.view.clone();
        game.step(&toggle)?;
        assert_eq!(target.draw(&game, None)?.0, 0);
        game.step(&toggle)?;
        assert_eq!(target.draw(&game, None)?.0, shown);
        assert!(target.renderer.material.view == texture);
        Ok(())
    }
}
