use glam::{Mat4, Vec2, Vec3};
use rgine_runtime::Mesh;

pub(super) const NEAR: f32 = 0.05;

#[derive(Clone, Copy)]
pub(super) struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    pub(super) fn from_mesh(mesh: &Mesh) -> Self {
        mesh.vertices.iter().fold(
            Self {
                min: Vec3::splat(f32::INFINITY),
                max: Vec3::splat(f32::NEG_INFINITY),
            },
            |bounds, &[x, y, z, ..]| {
                let point = Vec3::new(x, y, z);
                Self {
                    min: bounds.min.min(point),
                    max: bounds.max.max(point),
                }
            },
        )
    }

    pub(super) fn from_box(center: Vec3, size: Vec3) -> Self {
        Self {
            min: center - size * 0.5,
            max: center + size * 0.5,
        }
    }

    /// Smallest and largest clip-space X and Y of the box, grown by `margin`
    /// world units. `None` means that the box reaches behind the camera.
    pub(super) fn screen_rect(
        &self,
        matrix: Mat4,
        [x, y, z, sin, cos]: [f32; 5],
        margin: f32,
    ) -> Option<[Vec2; 2]> {
        let mut low = Vec2::INFINITY;
        let mut high = Vec2::NEG_INFINITY;
        for corner in 0..8 {
            let side = |bit: i32, min: f32, max: f32| {
                if corner >> bit & 1 == 0 {
                    min - margin
                } else {
                    max + margin
                }
            };
            let px = side(0, self.min.x, self.max.x);
            let py = side(1, self.min.y, self.max.y);
            let pz = side(2, self.min.z, self.max.z);
            let world = Vec3::new(px * cos - pz * sin + x, py + y, px * sin + pz * cos + z);
            let clip = matrix * world.extend(1.);
            if clip.w <= NEAR {
                return None;
            }
            let point = clip.truncate().truncate() / clip.w;
            low = low.min(point);
            high = high.max(point);
        }
        Some([low, high])
    }

    pub(super) fn projected_height(
        &self,
        view: Mat4,
        projection_y: f32,
        position: Vec3,
        sin: f32,
        cos: f32,
    ) -> f32 {
        let origin = view.transform_point3(position);
        let x_axis = view.transform_vector3(Vec3::new(cos, 0., sin));
        let z_axis = view.transform_vector3(Vec3::new(-sin, 0., cos));
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        for x in [self.min.x, self.max.x] {
            for y in [self.min.y, self.max.y] {
                let edge = origin + x_axis * x + view.y_axis.truncate() * y;
                for z in [self.min.z, self.max.z] {
                    let point = edge + z_axis * z;
                    if point.z >= -NEAR {
                        return f32::INFINITY;
                    }
                    let height = point.y / -point.z;
                    low = low.min(height);
                    high = high.max(height);
                }
            }
        }
        // Clip space spans two units vertically.
        (high - low) * projection_y * 0.5
    }
}

pub(super) fn screen_level(levels: &[(f32, usize)], height: f32, previous: usize) -> usize {
    if !height.is_finite() {
        return 0;
    }
    let desired = levels.partition_point(|(threshold, _)| height <= *threshold);
    if desired >= previous {
        return desired;
    }
    // Coarsen at the authored threshold. Require 10% more screen coverage
    // before returning to a finer level.
    let still_coarse =
        levels[..previous].partition_point(|(threshold, _)| height <= *threshold * 1.1);
    desired.max(still_coarse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_height_tracks_size_and_projection() {
        let small = Bounds {
            min: Vec3::splat(-0.5),
            max: Vec3::splat(0.5),
        };
        let large = Bounds {
            min: Vec3::splat(-1.),
            max: Vec3::splat(1.),
        };
        let height = |bounds: Bounds, projection| {
            bounds.projected_height(Mat4::IDENTITY, projection, Vec3::new(0., 0., -10.), 0., 1.)
        };
        assert!(height(large, 1.) > height(small, 1.) * 2.);
        assert_eq!(height(small, 2.), height(small, 1.) * 2.);
        assert!(
            large
                .projected_height(Mat4::IDENTITY, 1., Vec3::ZERO, 0., 1.)
                .is_infinite()
        );
    }

    #[test]
    fn screen_levels_hold_at_the_boundary_and_can_skip_levels() {
        let levels = [(0.25, 1), (0.1, 2)];
        assert_eq!(screen_level(&levels, 0.25, 0), 1);
        assert_eq!(screen_level(&levels, 0.26, 1), 1);
        assert_eq!(screen_level(&levels, 0.28, 1), 0);
        assert_eq!(screen_level(&levels, 0.09, 0), 2);
        assert_eq!(screen_level(&levels, 0.105, 2), 2);
        assert_eq!(screen_level(&levels, 0.12, 2), 1);
        assert_eq!(screen_level(&levels, f32::INFINITY, 2), 0);
    }
}
