use super::*;
use std::sync::Arc;
use winit::window::Window;

pub struct DesktopSurface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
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
        surface.configure(&renderer.device, &config);
        let info = adapter.get_info();
        Ok(Self {
            window: window.clone(),
            surface,
            config,
            renderer,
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
        let commands = self.renderer.draw(game, &view, None);
        self.renderer.queue.submit([commands.finish()]);
        image.present();
        Ok(true)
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
