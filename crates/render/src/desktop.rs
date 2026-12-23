use super::*;
use crate::{pixel_presenter::PixelPresenter, ui_layout::HudLayout, ui_overlay::UiOverlay};
use rgine_host::{
    native_failure::catch,
    platform::{Graphics, Touch},
};
use rgine_runtime::{Defect, PointerPhase};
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
    pixel_presenter: Option<PixelPresenter>,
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
            pixel_presenter: None,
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
            crate::safe_area::positioned_content_insets(
                [full.width, full.height],
                [outer.x, outer.y],
                [inner.x, inner.y],
                [content.width, content.height],
            )
        }
        #[cfg(not(target_os = "ios"))]
        [0; 4]
    }

    /// Nothing to draw into while the window is minimized or being resized.
    fn next_image(&mut self) -> Result<Option<wgpu::SurfaceTexture>> {
        self.renderer.check_device()?;
        let extent = self.size();
        if extent.width == 0 || extent.height == 0 {
            return Ok(None);
        }
        if extent.width != self.config.width || extent.height != self.config.height {
            self.config.width = extent.width;
            self.config.height = extent.height;
            self.reconfigure();
        }
        match self.surface.get_current_texture() {
            Ok(image) => Ok(Some(image)),
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.reconfigure();
                Ok(None)
            }
            Err(wgpu::SurfaceError::Timeout) => Ok(None),
            Err(error) => Err(Defect::new(Defect::GRAPHICS, error.to_string()).into()),
        }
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
        let mut encoder = self.render_to_view(game, &view, Some(hud))?;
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

    fn render_to_view(
        &mut self,
        game: &Session,
        view: &wgpu::TextureView,
        hud: Option<&HudLayout>,
    ) -> Result<wgpu::CommandEncoder> {
        let mut surface = game.surface_viewport();
        surface.width = self.config.width;
        surface.height = self.config.height;
        let presentation = game.project.manifest.pixel.map(|grid| grid.layout(surface));
        let render_size = presentation.map_or([surface.width, surface.height], |layout| {
            [layout.viewport.width, layout.viewport.height]
        });
        if self.renderer.size.width != render_size[0] || self.renderer.size.height != render_size[1]
        {
            let size = wgpu::Extent3d {
                width: render_size[0],
                height: render_size[1],
                depth_or_array_layers: 1,
            };
            self.renderer.size = size;
            self.renderer.depth = Renderer::make_depth(&self.renderer.device, size);
        }
        let mut commands = if presentation.is_some() {
            let presenter = self.pixel_presenter.get_or_insert_with(|| {
                PixelPresenter::new(&self.renderer.device, self.config.format)
            });
            let target = presenter.target(&self.renderer.device, self.config.format, render_size);
            self.renderer.draw(game, target, None)
        } else {
            self.renderer.draw(game, view, None)
        };
        if let Some(layout) = presentation {
            self.pixel_presenter
                .as_ref()
                .unwrap()
                .composite(&mut commands, view, layout);
        }
        if let Some(hud) = hud {
            self.ui.draw(
                &self.renderer.device,
                &self.renderer.queue,
                &mut commands,
                view,
                hud,
                [surface.width, surface.height],
                Some(game),
            )?;
        }
        Ok(commands)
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

impl Graphics for DesktopSurface {
    fn description(&self) -> String {
        format!("{} {}", self.backend, self.adapter)
    }

    fn draw(&mut self, game: &Session, hud: Option<&HudLayout>) -> Result<bool> {
        let Some(image) = self.next_image()? else {
            return Ok(false);
        };
        let view = image.texture.create_view(&Default::default());
        let commands = self.render_to_view(game, &view, hud)?;
        self.renderer.queue.submit([commands.finish()]);
        image.present();
        Ok(true)
    }

    fn draw_hud(&mut self, hud: &HudLayout) -> Result<()> {
        let Some(image) = self.next_image()? else {
            return Ok(());
        };
        let view = image.texture.create_view(&Default::default());
        let mut commands = self
            .renderer
            .device
            .create_command_encoder(&Default::default());
        drop(commands.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("empty screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations::default(),
            })],
            ..Default::default()
        }));
        self.ui.draw(
            &self.renderer.device,
            &self.renderer.queue,
            &mut commands,
            &view,
            hud,
            [self.config.width, self.config.height],
            None,
        )?;
        self.renderer.queue.submit([commands.finish()]);
        image.present();
        Ok(())
    }

    fn restart(self) -> Result<Self> {
        // The window outlives the renderer, even if releasing that one panics.
        let window = self.window.clone();
        let _ = catch(|| {
            drop(self);
            Ok(())
        });
        Self::new(window)
    }
}

pub fn touch(touch: winit::event::Touch) -> Touch {
    use winit::event::TouchPhase;
    Touch {
        id: touch.id,
        phase: match touch.phase {
            TouchPhase::Started => PointerPhase::Down,
            TouchPhase::Moved => PointerPhase::Move,
            TouchPhase::Ended => PointerPhase::Up,
            TouchPhase::Cancelled => PointerPhase::Cancel,
        },
        x: touch.location.x as f32,
        y: touch.location.y as f32,
    }
}
