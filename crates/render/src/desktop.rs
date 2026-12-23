use super::*;
use crate::{ui_layout::HudLayout, ui_overlay::UiOverlay};
use std::{
    collections::BTreeMap,
    sync::{Arc, mpsc},
};
use winit::window::Window;

pub struct DesktopSurface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    ui: UiOverlay,
    pub adapter: String,
    pub backend: String,
}

impl DesktopSurface {
    pub fn new(window: Arc<Window>) -> Result<Self> {
        if cfg!(target_os = "windows") {
            return match Self::with_backend(&window, wgpu::Backends::VULKAN) {
                Ok(surface) => Ok(surface),
                Err(vulkan) => Self::with_backend(&window, wgpu::Backends::DX12).map_err(|dx12|
                    anyhow::anyhow!("could not initialize Windows graphics (Vulkan: {vulkan:#}; Direct3D 12: {dx12:#})")
                ),
            };
        }
        let backend = if cfg!(any(target_os = "macos", target_os = "ios")) {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        Self::with_backend(&window, backend)
    }

    fn with_backend(window: &Arc<Window>, backends: wgpu::Backends) -> Result<Self> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))?;
        let extent = surface_size(window);
        let (width, height) = (extent.width.max(1), extent.height.max(1));
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| anyhow::anyhow!("no compatible native surface format"))?;
        config.present_mode = wgpu::PresentMode::Fifo;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let renderer = pollster::block_on(Renderer::new(&adapter, config.format, size, false))?;
        let ui = UiOverlay::new(&renderer.device, config.format)?;
        surface.configure(&renderer.device, &config);
        let info = adapter.get_info();
        Ok(Self {
            window: window.clone(),
            surface,
            config,
            renderer,
            ui,
            adapter: info.name,
            backend: format!("{:?}", info.backend),
        })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn size(&self) -> winit::dpi::PhysicalSize<u32> {
        surface_size(&self.window)
    }

    pub fn hud_scale_factor(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    pub fn safe_insets(&self) -> [u32; 4] {
        #[cfg(target_os = "ios")]
        {
            let (Ok(inner), Ok(outer)) =
                (self.window.inner_position(), self.window.outer_position())
            else {
                return [0; 4];
            };
            let full = self.window.outer_size();
            let content = self.window.inner_size();
            return crate::safe_area::positioned_content_insets(
                [full.width, full.height],
                [outer.x, outer.y],
                [inner.x, inner.y],
                [content.width, content.height],
            );
        }
        #[cfg(not(target_os = "ios"))]
        [0; 4]
    }

    pub fn draw(&mut self, game: &Session) -> Result<bool> {
        self.draw_with_hud(game, None)
    }

    pub fn draw_with_hud(&mut self, game: &Session, hud: Option<&HudLayout>) -> Result<bool> {
        let extent = self.size();
        if extent.width == 0 || extent.height == 0 {
            return Ok(false);
        }
        if extent.width != self.config.width || extent.height != self.config.height {
            self.config.width = extent.width;
            self.config.height = extent.height;
            self.reconfigure();
        }
        let image = match self.surface.get_current_texture() {
            Ok(image) => image,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.reconfigure();
                return Ok(false);
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let view = image.texture.create_view(&Default::default());
        let mut commands = self.renderer.draw(game, &view, None);
        if let Some(hud) = hud {
            self.ui.draw(
                &self.renderer.device,
                &self.renderer.queue,
                &mut commands,
                &view,
                hud,
                [self.config.width, self.config.height],
            )?;
        }
        self.renderer.queue.submit([commands.finish()]);
        image.present();
        Ok(true)
    }

    /// Sample the composited GPU output for an explicit installed-player smoke probe.
    pub fn hud_pixel_samples(
        &mut self,
        game: &Session,
        hud: &HudLayout,
    ) -> Result<BTreeMap<String, [u8; 4]>> {
        let width = self.config.width;
        let height = self.config.height;
        anyhow::ensure!(
            width <= 4096 && height <= 4096,
            "HUD smoke capture limited to 4096 pixels per axis"
        );
        anyhow::ensure!(
            matches!(
                self.config.format,
                wgpu::TextureFormat::Bgra8Unorm
                    | wgpu::TextureFormat::Bgra8UnormSrgb
                    | wgpu::TextureFormat::Rgba8Unorm
                    | wgpu::TextureFormat::Rgba8UnormSrgb
            ),
            "HUD smoke capture requires an eight-bit RGBA surface"
        );
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = self
            .renderer
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("HUD smoke capture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HUD smoke pixels"),
            size: (stride * height) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = target.create_view(&Default::default());
        let mut encoder = self.renderer.draw(game, &view, None);
        self.ui.draw(
            &self.renderer.device,
            &self.renderer.queue,
            &mut encoder,
            &view,
            hud,
            [width, height],
        )?;
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            size,
        );
        self.renderer.queue.submit([encoder.finish()]);
        let (send, recv) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        self.renderer.device.poll(wgpu::PollType::Wait)?;
        recv.recv()??;
        let mapped = buffer.slice(..).get_mapped_range();
        let sample = |x: u32, y: u32| {
            let start = (y * stride + x * 4) as usize;
            let pixel = &mapped[start..start + 4];
            if matches!(
                self.config.format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            ) {
                [pixel[2], pixel[1], pixel[0], pixel[3]]
            } else {
                [pixel[0], pixel[1], pixel[2], pixel[3]]
            }
        };
        let mut result = BTreeMap::new();
        result.insert("origin".into(), sample(0, 0));
        for node in &hud.nodes {
            if node.rect.width <= 0. || node.rect.height <= 0. {
                continue;
            }
            // Probe the box away from glyph coverage when the node has text.
            let (x, y) = if node.text.is_some() {
                (node.rect.x + 2., node.rect.y + 2.)
            } else {
                (
                    node.rect.x + node.rect.width / 2.,
                    node.rect.y + node.rect.height / 2.,
                )
            };
            let x = x as i32;
            let y = y as i32;
            if x >= 0 && y >= 0 && x < width as i32 && y < height as i32 {
                result.insert(node.id.clone(), sample(x as u32, y as u32));
            }
        }
        Ok(result)
    }

    fn reconfigure(&mut self) {
        self.surface.configure(&self.renderer.device, &self.config);
        let size = wgpu::Extent3d {
            width: self.config.width,
            height: self.config.height,
            depth_or_array_layers: 1,
        };
        self.renderer.size = size;
        self.renderer.depth = Renderer::make_depth(&self.renderer.device, size);
    }
}

fn surface_size(window: &Window) -> winit::dpi::PhysicalSize<u32> {
    if cfg!(target_os = "ios") {
        window.outer_size()
    } else {
        window.inner_size()
    }
}
