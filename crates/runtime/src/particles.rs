use crate::{PresentationPool, PresentationPoolStats, TICK_RATE, project::valid_id};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_CAPACITY: usize = 4096;
const MAX_SPAWN_PER_TICK: usize = 256;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Particles {
    pub capacity: usize,
    pub emitters: BTreeMap<String, Emitter>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Emitter {
    pub sprite: [i32; 4],
    pub size: [u32; 2],
    pub lifetime: [u32; 2],
    #[serde(default)]
    pub velocity: [[f32; 2]; 2],
    #[serde(default)]
    pub acceleration: [f32; 2],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuous: Option<ContinuousEmission>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContinuousEmission {
    pub position: [f32; 2],
    pub count: usize,
    pub interval_ticks: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParticleBurst {
    emitter: String,
    position: [f32; 2],
    count: usize,
}

fn bounded(vector: [f32; 2], limit: f32) -> bool {
    vector.into_iter().all(|n| n.abs() <= limit)
}

impl Particles {
    pub(crate) fn validate(&self, atlas: [u32; 2]) -> Result<()> {
        ensure!(
            atlas.into_iter().all(|axis| axis > 0),
            "particle emitters require a scene atlas"
        );
        ensure!(
            (1..=MAX_CAPACITY).contains(&self.capacity),
            "invalid particle capacity"
        );
        ensure!(
            (1..=32).contains(&self.emitters.len()),
            "invalid particle emitter count"
        );
        let mut scheduled = 0;
        for (name, emitter) in &self.emitters {
            ensure!(valid_id(name), "invalid particle emitter ID {name}");
            let [x, y, w, h] = emitter.sprite;
            ensure!(
                x >= 0
                    && y >= 0
                    && w > 0
                    && h > 0
                    && x.saturating_add(w) <= atlas[0] as i32
                    && y.saturating_add(h) <= atlas[1] as i32,
                "particle sprite outside atlas"
            );
            ensure!(
                (1..=2048).contains(&emitter.size[0]) && emitter.size[1] <= 2048,
                "invalid particle size"
            );
            let [min, max] = emitter.lifetime;
            ensure!(
                min >= 1 && min <= max && max <= 600,
                "invalid particle lifetime"
            );
            let [min, max] = emitter.velocity;
            ensure!(
                bounded(min, 10_000.)
                    && bounded(max, 10_000.)
                    && min.into_iter().zip(max).all(|(a, b)| a <= b)
                    && bounded(emitter.acceleration, 10_000.),
                "invalid particle motion"
            );
            if let Some(emission) = &emitter.continuous {
                ensure!(
                    (1..=MAX_SPAWN_PER_TICK).contains(&emission.count)
                        && (1..=3600).contains(&emission.interval_ticks)
                        && bounded(emission.position, 1e6),
                    "invalid continuous particle emission for {name}"
                );
                scheduled += emission.count;
            }
        }
        ensure!(
            scheduled <= MAX_SPAWN_PER_TICK,
            "continuous particle emissions exceed the per-tick budget"
        );
        Ok(())
    }

    pub(crate) fn validate_bursts(config: Option<&Self>, bursts: &[ParticleBurst]) -> Result<()> {
        if bursts.is_empty() {
            return Ok(());
        }
        let config = config.context("particle bursts require scene particles")?;
        let mut total = 0;
        for burst in bursts {
            ensure!(
                config.emitters.contains_key(&burst.emitter),
                "unknown particle emitter {}",
                burst.emitter
            );
            ensure!(
                (1..=MAX_SPAWN_PER_TICK).contains(&burst.count) && bounded(burst.position, 1e6),
                "invalid particle burst"
            );
            total += burst.count;
            ensure!(
                total <= MAX_SPAWN_PER_TICK,
                "particle bursts exceed the per-tick budget"
            );
        }
        Ok(())
    }
}

struct Particle {
    sprite: [i32; 4],
    start: [f32; 2],
    velocity: [f32; 2],
    acceleration: [f32; 2],
    size: [u32; 2],
    born: u64,
    lifetime: u32,
    lit: bool,
}

#[derive(Serialize)]
pub struct ParticleDraw {
    pub sprite: [i32; 4],
    pub position: [f32; 2],
    pub size: f32,
    pub lit: bool,
}

pub(crate) struct SceneParticles {
    pool: PresentationPool<Particle>,
    entered: u64,
}

impl SceneParticles {
    pub(crate) fn new(config: &Particles, tick: u64) -> Result<Self> {
        Ok(Self {
            pool: PresentationPool::new(config.capacity)?,
            entered: tick,
        })
    }

    pub(crate) fn step(
        &mut self,
        config: &Particles,
        tick: u64,
        seed: u32,
        bursts: &[ParticleBurst],
    ) {
        self.pool
            .retain(|particle| tick - particle.born < u64::from(particle.lifetime));
        let mut random = Random(tick ^ (u64::from(seed) << 32));
        for burst in bursts {
            self.spawn(
                &config.emitters[&burst.emitter],
                burst.position,
                burst.count,
                tick,
                &mut random,
            );
        }
        let elapsed = tick - self.entered;
        for emitter in config.emitters.values() {
            if let Some(continuous) = &emitter.continuous
                && elapsed != 0
                && elapsed.is_multiple_of(u64::from(continuous.interval_ticks))
            {
                self.spawn(
                    emitter,
                    continuous.position,
                    continuous.count,
                    tick,
                    &mut random,
                );
            }
        }
    }

    fn spawn(
        &mut self,
        emitter: &Emitter,
        start: [f32; 2],
        count: usize,
        tick: u64,
        random: &mut Random,
    ) {
        let [min, max] = emitter.lifetime;
        for _ in 0..count {
            let lifetime = min + random.next() % (max - min + 1);
            let velocity = std::array::from_fn(|axis| {
                let [min, max] = emitter.velocity.map(|pair| pair[axis]);
                min + (max - min) * ((random.next() >> 8) as f32 / 16_777_216.)
            });
            let _ = self.pool.insert(Particle {
                sprite: emitter.sprite,
                start,
                velocity,
                acceleration: emitter.acceleration,
                size: emitter.size,
                born: tick,
                lifetime,
                lit: emitter.lit,
            });
        }
    }

    pub(crate) fn draws(&self, tick: u64) -> impl Iterator<Item = ParticleDraw> {
        self.pool.iter().map(move |(_, p)| {
            let age = (tick - p.born) as f32;
            let seconds = age / TICK_RATE as f32;
            let position = std::array::from_fn(|axis| {
                p.start[axis]
                    + p.velocity[axis] * seconds
                    + 0.5 * p.acceleration[axis] * seconds * seconds
            });
            let [start, end] = p.size.map(|n| n as f32);
            ParticleDraw {
                sprite: p.sprite,
                position,
                size: start + (end - start) * (age / p.lifetime as f32),
                lit: p.lit,
            }
        })
    }

    pub(crate) fn stats(&self) -> PresentationPoolStats {
        self.pool.stats()
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let bits = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        let bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((bits ^ (bits >> 31)) >> 32) as u32
    }
}
