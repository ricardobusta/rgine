//! Unlit, translucent water surfaces drawn after the solid scene.
use super::{Session, Vec3, Vertex};
use rgine_runtime::{MAX_WATER_PATTERNS, PatternNoise};
use wgpu::util::DeviceExt;

struct Surface {
    center: Vec3,
    vertices: std::ops::Range<u32>,
}

pub struct PatternedWater {
    pipeline: wgpu::RenderPipeline,
    patterns: wgpu::Buffer,
    vertices: Option<wgpu::Buffer>,
    surfaces: Vec<Surface>,
}

// Five vec4 values per pattern. The shader names the same fields.
type Pattern = [[f32; 4]; 5];

impl PatternedWater {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water pattern"),
            source: wgpu::ShaderSource::Wgsl(include_str!("water_pattern.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("patterned water"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Uint8x4],
                }],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if format.is_srgb() {
                    "fragment"
                } else {
                    "encode_srgb"
                }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            cache: None,
            multiview: None,
        });
        let patterns = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water patterns"),
            size: (MAX_WATER_PATTERNS * size_of::<Pattern>()) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            patterns,
            vertices: None,
            surfaces: Vec::new(),
        }
    }

    /// The patterns seen through one camera.
    pub fn bindings(&self, device: &wgpu::Device, camera: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water pattern bindings"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.patterns.as_entire_binding(),
                },
            ],
        })
    }

    pub fn count(&self) -> u32 {
        self.surfaces.last().map_or(0, |s| s.vertices.end)
    }

    pub fn bytes(&self) -> u64 {
        self.vertices.as_ref().map_or(0, wgpu::Buffer::size)
    }

    pub fn rebuild(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        game: &Session,
        hidden: &[String],
    ) {
        self.vertices = None;
        self.surfaces.clear();
        let scene = &game.project.scenes[&game.frame.scene];
        let patterns = scene.water_patterns();
        let mut vertices = Vec::new();
        for entity in &scene.entities {
            let Some(water) = entity.components.water else {
                continue;
            };
            let mesh = entity
                .components
                .asset
                .as_deref()
                .and_then(|id| game.assets.mesh(id));
            let Some(mesh) = mesh.filter(|_| !hidden.contains(&entity.id)) else {
                continue;
            };
            let index = patterns
                .iter()
                .position(|p| *p == water.look())
                .unwrap_or(0) as u8;
            let offset = Vec3::from_array(game.frame.scene_position(entity));
            let start = vertices.len() as u32;
            let mut low = Vec3::INFINITY;
            let mut high = Vec3::NEG_INFINITY;
            vertices.extend(mesh.vertices.iter().map(|&[x, y, z, r, g, b, u, v]| {
                let position = Vec3::new(x, y, z) + offset;
                low = low.min(position);
                high = high.max(position);
                Vertex {
                    position: position.to_array(),
                    color: [r, g, b],
                    uv: if mesh.has_uv {
                        [u * water.size[0], v * water.size[1]]
                    } else {
                        [position.x, position.z]
                    },
                    material: [index, 0, 0, 0],
                }
            }));
            self.surfaces.push(Surface {
                center: (low + high) * 0.5,
                vertices: start..vertices.len() as u32,
            });
        }
        if vertices.is_empty() {
            self.surfaces.clear();
            return;
        }
        let mut data = [Pattern::default(); MAX_WATER_PATTERNS];
        for (slot, p) in data.iter_mut().zip(&patterns) {
            let [a, b, c] = p.colors;
            let [[ux, uy], [vx, vy]] = p.flow;
            *slot = [
                [a[0], a[1], a[2], p.opacity],
                [b[0], b[1], b[2], p.cells],
                [c[0], c[1], c[2], p.contrast],
                [ux, uy, vx, vy],
                [
                    p.steps as f32,
                    p.pixels,
                    f32::from(p.noise == PatternNoise::Value),
                    0.,
                ],
            ];
        }
        queue.write_buffer(&self.patterns, 0, bytemuck::cast_slice(data.as_flattened()));
        self.vertices = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("patterned water surfaces"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
        );
    }

    /// Blend the surfaces from the farthest to the nearest.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, bindings: &wgpu::BindGroup, eye: Vec3) {
        let Some(vertices) = &self.vertices else {
            return;
        };
        let mut order: Vec<_> = self.surfaces.iter().collect();
        order.sort_by(|a, b| {
            let distance = |s: &Surface| s.center.distance_squared(eye);
            distance(b).total_cmp(&distance(a))
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bindings, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        for surface in order {
            pass.draw(surface.vertices.clone(), 0..1);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::capture;
    use anyhow::Result;
    use rgine_runtime::{Input, Project, Session, Viewport};
    use serde_json::{Value, json};

    fn quad(uv: bool, half: f32, color: [f32; 3]) -> Vec<u8> {
        let mut data = if uv {
            b"RGM2".to_vec()
        } else {
            b"RGM1".to_vec()
        };
        for [x, y] in [
            [-1., -1.],
            [1., -1.],
            [1., 1.],
            [-1., -1.],
            [1., 1.],
            [-1., 1.],
        ] {
            let mut row = vec![x * half, y * half, 0., color[0], color[1], color[2]];
            if uv {
                row.extend([(x + 1.) / 2., (1. - y) / 2.]);
            }
            data.extend(row.iter().flat_map(|v: &f32| v.to_le_bytes()));
        }
        data
    }

    fn start(scene: Value) -> Result<Session> {
        let mut atlas = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut atlas, 2, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()?
                .write_image_data(&[0, 0, 0, 255, 255, 255])?;
        }
        let project = Project::read(|path| {
            Ok(match path {
                "game.toml" => br#"version=1
name="Surface probe"
description="Engine-owned surface fixture"
entry="room"
actions=[]
[scenes]
room="room.json"
[assets]
atlas={path="atlas.png"}
textured={path="textured.rgm"}
back={path="back.rgm"}
front={path="front.rgm"}
"#
                .to_vec(),
                "room.json" => serde_json::to_vec(&scene)?,
                "room.rhai" => b"fn update(s,e) { #{state:s} }".to_vec(),
                "atlas.png" => atlas.clone(),
                "textured.rgm" => quad(true, 4., [1.; 3]),
                "back.rgm" => quad(false, 4., [1., 0., 0.]),
                "front.rgm" => quad(false, 1., [1.; 3]),
                _ => anyhow::bail!("unexpected fixture file {path}"),
            })
        })?;
        let mut game = Session::start(project, 1)?;
        game.step(&Input {
            viewport: Some(Viewport {
                width: 160,
                height: 120,
                insets: [0; 4],
            }),
            ..Default::default()
        })?;
        Ok(game)
    }

    fn row(scene: Value) -> Result<Vec<[u8; 3]>> {
        let image = capture(&start(scene)?)?;
        let mut reader = png::Decoder::new(std::io::Cursor::new(image.png)).read_info()?;
        let mut pixels = vec![0; reader.output_buffer_size().expect("fixture size")];
        reader.next_frame(&mut pixels)?;
        let start = 60 * 160 * 4;
        Ok(pixels[start..start + 160 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2]])
            .collect())
    }

    fn scene(entities: Value) -> Value {
        json!({"id":"room", "version":1, "script":"room.rhai", "fixed_camera":true,
            "spawn":[0,0,0], "ambient":[0,0,0],
            "lighting":{"ambient":[1,1,1],"sunlight":[0,0,0]}, "entities":entities})
    }

    fn water(id: &str, z: f32, color: [f32; 3]) -> Value {
        json!({"id":id, "position":[0,0,z], "components":{"asset":"front","material":"water",
            "water":{"colors":[color,color,color],"opacity":0.5,"cells":2,"contrast":1}}})
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn patterned_water_blends_over_solids_from_back_to_front() -> Result<()> {
        // Listed nearest first, so entity order alone would lose the far surface.
        let pixels = row(scene(json!([
            {"id":"back","position":[0,0,-4],"components":{"asset":"back"}},
            water("near", -2., [0., 0., 1.]),
            water("far", -3., [0., 1., 0.]),
        ])))?;
        assert_eq!(pixels[2], [255, 0, 0]);
        // Linear mixes: red 0.25, green 0.25, blue 0.5.
        let [r, g, b] = pixels[80];
        assert!(
            r.abs_diff(137) <= 2 && g.abs_diff(137) <= 2 && b.abs_diff(188) <= 2,
            "{r} {g} {b}"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn value_noise_is_smooth_and_moves_with_the_flow() -> Result<()> {
        let draw = |noise: &str, flow: f32| {
            row(scene(
                json!([{"id":"pool","position":[0,0,-2],"components":{"asset":"textured","material":"water",
                "water":{"colors":[[0,0,0],[0.5,0.5,0.5],[1,1,1]],"opacity":1,"size":[4,4],"cells":6,
                         "noise":noise,"flow":[[flow,0],[0,0]]}}}]),
            ))
        };
        let still = draw("value", 0.)?;
        let tones: std::collections::BTreeSet<_> = still.iter().collect();
        assert!(tones.len() > 20, "{} tones", tones.len());
        // Neighbours stay close where the noise is interpolated.
        let steepest = still.windows(2).map(|p| p[0][0].abs_diff(p[1][0])).max();
        assert!(steepest < Some(60), "{steepest:?}");
        assert_ne!(still, draw("cellular", 0.)?);
        assert_ne!(still, draw("value", 30.)?);
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn water_pattern_snaps_to_bands_and_blocks() -> Result<()> {
        let entity = |steps: u32, pixels: u32| {
            json!([{"id":"pool","position":[0,0,-2],"components":{"asset":"textured","material":"water",
                "water":{"colors":[[0,0,0],[0.5,0.5,0.5],[1,1,1]],"opacity":1,"size":[4,4],"cells":6,
                         "steps":steps,"pixels":pixels}}}])
        };
        let distinct =
            |row: &[[u8; 3]]| row.iter().collect::<std::collections::BTreeSet<_>>().len();
        let changes = |row: &[[u8; 3]]| row.windows(2).filter(|p| p[0] != p[1]).count();
        let smooth = row(scene(entity(0, 0)))?;
        let banded = row(scene(entity(3, 0)))?;
        let blocks = row(scene(entity(0, 4)))?;
        assert!(distinct(&smooth) > 20);
        assert!((2..=4).contains(&distinct(&banded)));
        assert!(changes(&blocks) <= 8 && changes(&blocks) > 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn scene_options_change_field_of_view_and_texel_edges() -> Result<()> {
        let mut wide =
            scene(json!([{"id":"back","position":[0,0,-12],"components":{"asset":"back"}}]));
        let red = |row: Vec<[u8; 3]>| row.iter().filter(|p| p[0] > 200).count() as f32;
        let before = red(row(wide.clone())?);
        wide["vertical_fov"] = json!(65);
        assert_eq!(red(row(wide.clone())?), before);
        wide["vertical_fov"] = json!(45);
        let expected = before * 32.5_f32.to_radians().tan() / 22.5_f32.to_radians().tan();
        assert!((red(row(wide)?) - expected).abs() <= 2.);

        let mut textured =
            scene(json!([{"id":"wall","position":[0,0,-4],"components":{"asset":"textured"}}]));
        textured["material_atlas"] = json!("atlas");
        let grey = |row: Vec<[u8; 3]>| row.iter().filter(|p| (20..235).contains(&p[0])).count();
        assert!(grey(row(textured.clone())?) > 20);
        textured["material_filter"] = json!("nearest");
        assert_eq!(grey(row(textured)?), 0);
        Ok(())
    }

    #[test]
    fn rejects_invalid_surface_options() {
        let valid = scene(json!([water("pool", -2., [0.; 3])]));
        assert!(start(valid.clone()).is_ok());
        for (pointer, value) in [
            ("/entities/0/components/water/opacity", json!(1.5)),
            ("/entities/0/components/water/cells", json!(0)),
            ("/entities/0/components/water/contrast", json!(0)),
            ("/entities/0/components/material", json!("vertex_color")),
        ] {
            let mut scene = valid.clone();
            *scene.pointer_mut(pointer).expect("fixture field") = value;
            assert!(start(scene).is_err(), "{pointer}");
        }
        for (key, value) in [
            ("vertical_fov", json!(0)),
            ("material_filter", json!("cubic")),
            ("music", json!({"asset":"atlas"})),
            ("music", json!({"asset":"missing"})),
        ] {
            let mut scene = valid.clone();
            scene[key] = value;
            assert!(start(scene).is_err(), "{key}");
        }
        let many: Vec<_> = (0..9)
            .map(|i| water(&format!("w{i}"), -2., [i as f32 / 10., 0., 0.]))
            .collect();
        assert!(start(scene(json!(many))).is_err());
    }
}
