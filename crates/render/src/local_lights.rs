use glam::Vec3;
use rgine_runtime::{LocalLight, MAX_LOCAL_LIGHTS};

pub(super) struct LocalLights {
    buffer: wgpu::Buffer,
    pub(super) bindings: wgpu::BindGroup,
}

impl LocalLights {
    pub(super) fn new(device: &wgpu::Device, pipeline: &wgpu::RenderPipeline) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene point and spot lights"),
            size: (1 + 4 * MAX_LOCAL_LIGHTS) as u64 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene point and spot lights"),
            layout: &pipeline.get_bind_group_layout(2),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        Self { buffer, bindings }
    }

    pub(super) fn update(&self, queue: &wgpu::Queue, lights: &[LocalLight], hidden: &[String]) {
        let mut data = [[0.; 4]; 1 + 4 * MAX_LOCAL_LIGHTS];
        let mut count = 0;
        let on = |light: &&LocalLight| {
            light
                .entity()
                .is_none_or(|id| !hidden.iter().any(|h| h == id))
        };
        for light in lights.iter().filter(on) {
            let (position, color, range, intensity, direction, limits) = match light.clone() {
                LocalLight::Point {
                    position,
                    color,
                    range,
                    intensity,
                    ..
                } => (position, color, range, intensity, Vec3::ZERO, [0.; 4]),
                LocalLight::Spot {
                    position,
                    color,
                    range,
                    intensity,
                    direction,
                    inner_angle,
                    outer_angle,
                    ..
                } => (
                    position,
                    color,
                    range,
                    intensity,
                    Vec3::from_array(direction).normalize(),
                    [
                        inner_angle.to_radians().cos(),
                        outer_angle.to_radians().cos(),
                        1.,
                        0.,
                    ],
                ),
            };
            if intensity == 0. || color == [0.; 3] {
                continue;
            }
            if count == MAX_LOCAL_LIGHTS {
                break;
            }
            let index = 1 + count * 4;
            data[index] = Vec3::from_array(position).extend(range.recip()).to_array();
            data[index + 1] = (Vec3::from_array(color) * intensity).extend(0.).to_array();
            data[index + 2] = direction.extend(0.).to_array();
            data[index + 3] = limits;
            count += 1;
        }
        data[0][0] = count as f32;
        queue.write_buffer(
            &self.buffer,
            0,
            bytemuck::cast_slice(&data[..1 + 4 * count]),
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use crate::capture;
    use anyhow::Result;
    use rgine_runtime::{Project, Session};
    use serde_json::{Value, json};
    use std::io::Cursor;

    fn pixel(lights: Value, x: usize, pbr: bool) -> Result<[u8; 4]> {
        pixel_with("fn update(s,e) { #{state:s} }", lights, x, pbr)
    }

    fn pixel_with(script: &str, lights: Value, x: usize, pbr: bool) -> Result<[u8; 4]> {
        let scene = json!({
            "version":1, "id":"room", "script":"room.rhai", "fixed_camera":true,
            "entities":[{"id":"wall", "position":[0., 0.55, -5.],
                "components":{"bounds":[20., 20., 0.2], "color":[255,255,255],
                    "pbr":pbr.then(|| json!({"roughness":0.5}))}},
                {"id":"lamp", "position":[0., 0., 50.], "movable":false}],
            "lighting":{"ambient":[0.,0.,0.], "local_lights":lights}
        });
        let mut game = Session::start(
            Project::read(|path| {
                Ok(match path {
                    "game.toml" => br#"version=1
name="Lighting probe"
description="Engine-owned local light verification"
entry="room"
actions=[]
[scenes]
room="room.json"
"#
                    .to_vec(),
                    "room.json" => serde_json::to_vec(&scene)?,
                    "room.rhai" => script.as_bytes().to_vec(),
                    _ => anyhow::bail!("unexpected fixture file"),
                })
            })?,
            1,
        )?;
        game.step(&rgine_runtime::Input {
            viewport: Some(rgine_runtime::Viewport {
                width: 160,
                height: 120,
                insets: [0; 4],
            }),
            ..Default::default()
        })?;
        let image = capture(&game)?;
        let mut reader = png::Decoder::new(Cursor::new(image.png)).read_info()?;
        let mut pixels = vec![0; reader.output_buffer_size().expect("fixture size")];
        reader.next_frame(&mut pixels)?;
        let start = (60 * 160 + x) * 4;
        Ok(pixels[start..start + 4].try_into()?)
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn a_light_follows_its_entity_and_leaves_its_slot() -> Result<()> {
        // The nine lamp lights fill all eight slots until the lamp hides.
        let mut lights = vec![
            json!({"kind":"point","position":[0.,0.55,-3.],"color":[1.,0.,0.],"range":5.,"entity":"lamp"});
            9
        ];
        lights.push(json!({"kind":"point","position":[0.,0.55,-3.],"color":[0.,0.,1.],"range":5.}));
        let on = pixel(json!(lights), 80, false)?;
        assert!(on[0] > 100 && on[2] == 0, "{on:?}");
        let script = "fn update(s,e) { #{state:#{hidden:#{lamp:true}}} }";
        let off = pixel_with(script, json!(lights), 80, false)?;
        assert!(off[0] == 0 && off[2] > 100, "{off:?}");
        Ok(())
    }

    #[test]
    #[ignore = "requires an offscreen graphics adapter"]
    fn point_range_and_spot_cone_render_on_diffuse_and_pbr_meshes() -> Result<()> {
        let point = |range| {
            json!([{"kind":"point","position":[0.,0.55,-3.],
            "color":[1.,0.,0.],"range":range}])
        };
        let spot = |direction| {
            json!([{"kind":"spot","position":[0.,0.55,-3.],
            "color":[0.,0.,1.],"range":5.,"direction":direction,"inner_angle":10.,"outer_angle":24.}])
        };
        assert_eq!(pixel(point(1.), 80, false)?[..3], [0; 3]);
        let red = pixel(point(5.), 80, false)?;
        assert!(red[0] > 100 && red[1..3] == [0, 0], "{red:?}");
        let blue = pixel(spot([0., 0., -1.]), 80, true)?;
        assert!(blue[2] > 100 && blue[..2] == [0, 0], "{blue:?}");
        assert_eq!(pixel(spot([0., 0., -1.]), 130, true)?[..3], [0; 3]);
        assert_eq!(pixel(spot([0., 0., 1.]), 80, true)?[..3], [0; 3]);
        Ok(())
    }
}
