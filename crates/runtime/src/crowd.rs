//! Many walking figures along authored paths. Each pose is a function of the
//! figure's number and the clock, so a crowd has no state to simulate or save.
use crate::{MeshLod, Pbr};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_CROWD: u32 = 8192;
const MAX_PATHS: usize = 256;
const MAX_POINTS: usize = 256;
const MAX_MEMBERS: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Crowd {
    /// Figures shown when the script does not choose a number, and its upper limit.
    pub count: u32,
    pub members: Vec<CrowdMember>,
    pub paths: Vec<CrowdPath>,
    /// Slowest and fastest walk in world units per second.
    pub speed: [f32; 2],
    /// Distance walked during one cycle of the mesh frames.
    pub stride: f32,
    /// Keep the figures in groups instead of spreading them over the paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<CrowdGroups>,
    #[serde(skip)]
    pub(crate) routes: Vec<Route>,
}

/// The look of some of the figures. They are shared out evenly.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrowdMember {
    pub asset: String,
    /// Meshes that follow `asset` in the walk cycle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
    /// Coarser meshes by distance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lod: Vec<MeshLod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pbr: Option<Pbr>,
}

/// Groups that start at equal distances along all paths together.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrowdGroups {
    pub count: u32,
    /// Distance along the path that one group takes up.
    pub length: f32,
}

/// A closed loop. The last point leads back to the first.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrowdPath {
    pub points: Vec<[f32; 3]>,
    /// Figures spread over this width around the line.
    #[serde(default)]
    pub width: f32,
}

/// What a script changes about a crowd in one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CrowdControl {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// Clock of the crowd in ticks. Without it the crowd follows the scene clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<f64>,
}

/// Where one figure stands and how far it is through its walk cycle, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrowdPose {
    pub member: usize,
    pub position: [f32; 3],
    /// Unit direction on the ground.
    pub facing: [f32; 2],
    pub cycle: f32,
}

/// A path with its corners measured.
#[derive(Clone, Debug)]
pub(crate) struct Route {
    points: Vec<[f32; 3]>,
    /// Sideways direction at each point, long enough to keep the lane width.
    sides: Vec<[f32; 2]>,
    /// Distance from the first point to the end of each segment.
    ends: Vec<f64>,
    width: f32,
}

impl Route {
    fn new(path: &CrowdPath) -> Result<Self> {
        let count = path.points.len();
        ensure!(
            (2..=MAX_POINTS).contains(&count)
                && path.points.iter().flatten().all(|n| n.abs() <= 1.0e6)
                && (0.0..=1000.0).contains(&path.width),
            "a crowd path needs 2 to {MAX_POINTS} finite points and a width from 0 to 1000"
        );
        let direction = |index: usize| {
            let [a, b] = [path.points[index % count], path.points[(index + 1) % count]];
            let [x, z] = [b[0] - a[0], b[2] - a[2]];
            let length = crate::math::hypot(x, z);
            (length > 1e-3).then(|| [x / length, z / length])
        };
        let mut ends = Vec::with_capacity(count);
        let mut sides = Vec::with_capacity(count);
        let mut total = 0.;
        for index in 0..count {
            let (Some(before), Some(after)) = (direction(index + count - 1), direction(index))
            else {
                anyhow::bail!("neighbouring points of a crowd path must differ on the ground");
            };
            let [x, z] = [before[0] + after[0], before[1] + after[1]];
            // Twice the squared cosine of half the turn. It limits sharp corners.
            let scale = 1. / (1. + before[0] * after[0] + before[1] * after[1]).max(0.5);
            sides.push([-z * scale, x * scale]);
            let [a, b] = [path.points[index], path.points[(index + 1) % count]];
            total += (0..3)
                .map(|axis| f64::from(b[axis] - a[axis]).powi(2))
                .sum::<f64>()
                .sqrt();
            ends.push(total);
        }
        Ok(Self {
            points: path.points.clone(),
            sides,
            ends,
            width: path.width,
        })
    }

    fn length(&self) -> f64 {
        self.ends[self.ends.len() - 1]
    }

    fn at(&self, distance: f64, lane: f32) -> [f32; 3] {
        let distance = distance.rem_euclid(self.length());
        let last = self.ends.len() - 1;
        let index = self.ends.partition_point(|end| *end <= distance).min(last);
        let start = index.checked_sub(1).map_or(0., |before| self.ends[before]);
        let part = ((distance - start) / (self.ends[index] - start)) as f32;
        let next = (index + 1) % self.points.len();
        let mix = |a: f32, b: f32| a + (b - a) * part;
        let [a, b] = [self.points[index], self.points[next]];
        let [from, to] = [self.sides[index], self.sides[next]];
        [
            mix(a[0], b[0]) + mix(from[0], to[0]) * lane,
            mix(a[1], b[1]),
            mix(a[2], b[2]) + mix(from[1], to[1]) * lane,
        ]
    }
}

/// An even spread from 0 to 1 over the figures, different for each use.
fn spread(index: u32, step: f64) -> f64 {
    (f64::from(index) * step + 0.5).fract()
}

impl Crowd {
    pub(crate) fn compile(&mut self) -> Result<()> {
        ensure!(
            (1..=MAX_CROWD).contains(&self.count),
            "crowd count must be from 1 to {MAX_CROWD}"
        );
        ensure!(
            (1..=MAX_MEMBERS).contains(&self.members.len())
                && (1..=MAX_PATHS).contains(&self.paths.len()),
            "a crowd needs 1 to {MAX_MEMBERS} members and 1 to {MAX_PATHS} paths"
        );
        let [slow, fast] = self.speed;
        ensure!(
            slow >= 0. && fast >= slow && fast <= 100. && (0.01..=1000.0).contains(&self.stride),
            "crowd speed must be an increasing pair from 0 to 100, and stride from 0.01 to 1000"
        );
        if let Some(groups) = self.groups {
            ensure!(
                (1..=1024).contains(&groups.count) && (0.0..=1000.0).contains(&groups.length),
                "crowd groups need a count from 1 to 1024 and a length from 0 to 1000"
            );
        }
        self.routes = self.paths.iter().map(Route::new).collect::<Result<_>>()?;
        Ok(())
    }

    pub fn shown(&self, control: CrowdControl) -> u32 {
        control.count.unwrap_or(self.count)
    }

    /// The pose of figure `index` at `tick`. Longer paths carry more figures.
    pub fn pose(&self, index: u32, tick: f64) -> CrowdPose {
        let total: f64 = self.routes.iter().map(Route::length).sum();
        let place = spread(index, 0.618_033_988_749_895);
        let mut start = self.groups.map_or(place * total, |groups| {
            let group = f64::from(index % groups.count) / f64::from(groups.count);
            (group * total + place * f64::from(groups.length)) % total
        });
        let mut route = &self.routes[0];
        for next in &self.routes {
            route = next;
            if start < next.length() {
                break;
            }
            start -= next.length();
        }
        let speed = f64::from(self.speed[0])
            + f64::from(self.speed[1] - self.speed[0]) * spread(index, 0.754_877_666_246_693);
        let lane = (spread(index, 0.569_840_290_998_053) as f32 - 0.5) * route.width;
        let walked = start + speed * tick / f64::from(crate::TICK_RATE);
        let position = route.at(walked, lane);
        // Looking ahead turns the figure gradually around corners.
        let ahead = route.at(walked + 0.4, lane);
        let [x, z] = [ahead[0] - position[0], ahead[2] - position[2]];
        let length = crate::math::hypot(x, z).max(1e-6);
        CrowdPose {
            // Every group mixes the members.
            member: (index / self.groups.map_or(1, |groups| groups.count)) as usize
                % self.members.len(),
            position,
            facing: [x / length, z / length],
            cycle: (walked / f64::from(self.stride)).rem_euclid(1.) as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crowd() -> Crowd {
        let member = |asset: &str| CrowdMember {
            asset: asset.into(),
            frames: Vec::new(),
            lod: Vec::new(),
            pbr: None,
        };
        let square = |x: f32| CrowdPath {
            points: vec![
                [x, 0., 0.],
                [x + 10., 0., 0.],
                [x + 10., 0., 10.],
                [x, 0., 10.],
            ],
            width: 2.,
        };
        let mut crowd = Crowd {
            count: 1000,
            members: vec![member("a"), member("b")],
            paths: vec![square(0.), square(100.)],
            speed: [1., 2.],
            stride: 1.5,
            groups: None,
            routes: Vec::new(),
        };
        crowd.compile().unwrap();
        crowd
    }

    #[test]
    fn figures_fill_their_lanes_and_move_without_jumps() {
        let crowd = crowd();
        let mut second = 0;
        for index in 0..crowd.count {
            let mut last = crowd.pose(index, 0.);
            assert_eq!(last.member, index as usize % 2);
            second += usize::from(last.position[0] > 50.);
            for tick in 1..1500 {
                let next = crowd.pose(index, f64::from(tick));
                let [x, z] = [0, 2].map(|axis| next.position[axis] - last.position[axis]);
                // The outer lane of a corner is longer than the line.
                assert!(x.hypot(z) <= 2. / 60. * 1.3, "{index} at {tick}: {x} {z}");
                let local = next.position[0] % 100.;
                assert!(
                    (-1.01..=11.01).contains(&(if local > 50. { local - 100. } else { local }))
                );
                let turn = next.facing[0] * last.facing[0] + next.facing[1] * last.facing[1];
                assert!(turn > 0.9, "{index} turned at {tick}");
                last = next;
            }
        }
        assert!((450..=550).contains(&second), "{second} on the second path");
    }

    #[test]
    fn poses_depend_only_on_the_clock() {
        let crowd = crowd();
        assert_eq!(crowd.pose(7, 1234.), crowd.pose(7, 1234.));
        assert_ne!(crowd.pose(7, 1234.), crowd.pose(7, 1235.));
    }

    #[test]
    fn groups_stay_together_and_reach_the_next_place() {
        let mut crowd = crowd();
        crowd.paths.truncate(1);
        crowd.speed = [1., 1.];
        crowd.groups = Some(CrowdGroups {
            count: 4,
            length: 2.,
        });
        crowd.compile().unwrap();
        // One side of the square is ten seconds long.
        for (tick, corner) in [(0., [0., 0.]), (600., [10., 0.]), (2400., [0., 0.])] {
            for index in (0..crowd.count).step_by(4) {
                let [x, _, z] = crowd.pose(index, tick).position;
                let away = (x - corner[0]).hypot(z - corner[1]);
                assert!(away < 3.5, "{index} is {away} from its corner at {tick}");
            }
        }
    }

    #[test]
    fn invalid_crowds_are_rejected() {
        let broken: [fn(&mut Crowd); 5] = [
            |crowd| crowd.count = MAX_CROWD + 1,
            |crowd| crowd.members.clear(),
            |crowd| crowd.speed = [2., 1.],
            |crowd| crowd.stride = f32::NAN,
            |crowd| crowd.paths[0].points[1] = crowd.paths[0].points[0],
        ];
        for change in broken {
            let mut crowd = crowd();
            change(&mut crowd);
            assert!(crowd.compile().is_err());
        }
    }
}
