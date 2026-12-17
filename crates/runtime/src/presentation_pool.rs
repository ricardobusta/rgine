//! Bounded storage for short-lived, non-authoritative presentation objects.
use anyhow::{Result as Validation, ensure};
use serde::{Deserialize, Serialize};
use std::collections::TryReserveError;

pub(crate) const MAX_SCENE_CUES: usize = 64;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PresentationCue {
    text: String,
    ticks: u32,
}

pub(crate) fn validate_cues(capacity: usize, cues: &[PresentationCue]) -> Validation<()> {
    ensure!(
        cues.is_empty() || capacity > 0,
        "presentation cues require presentation_capacity"
    );
    ensure!(
        cues.len() <= MAX_SCENE_CUES,
        "too many presentation cues in one step"
    );
    for cue in cues {
        ensure!(
            !cue.text.is_empty() && cue.text.len() <= 128 && (1..=600).contains(&cue.ticks),
            "presentation cue requires 1 to 128 UTF-8 bytes and 1 to 600 ticks"
        );
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LiveCue {
    pub(crate) text: String,
    expires_tick: u64,
    sequence: u64,
}

pub(crate) struct ScenePresentation {
    pool: PresentationPool<LiveCue>,
    sequence: u64,
}

impl ScenePresentation {
    pub(crate) fn new(capacity: usize) -> Result<Option<Self>, PresentationPoolError> {
        if capacity == 0 {
            return Ok(None);
        }
        Ok(Some(Self {
            pool: PresentationPool::new(capacity)?,
            sequence: 0,
        }))
    }

    pub(crate) fn step(&mut self, tick: u64, cues: Vec<PresentationCue>) {
        self.pool.retain(|cue| cue.expires_tick > tick);
        for cue in cues {
            self.sequence = self.sequence.saturating_add(1);
            let _ = self.pool.insert(LiveCue {
                text: cue.text,
                expires_tick: tick.saturating_add(cue.ticks.into()),
                sequence: self.sequence,
            });
        }
    }

    pub(crate) fn stats(&self) -> PresentationPoolStats {
        self.pool.stats()
    }

    pub(crate) fn latest(&self) -> Option<&LiveCue> {
        self.pool
            .iter()
            .map(|(_, cue)| cue)
            .max_by_key(|cue| cue.sequence)
    }
}

/// Opaque identity for one live value in a [`PresentationPool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PresentationHandle {
    index: u32,
    generation: u64,
}

/// Failure to reserve a fixed-capacity presentation pool.
#[derive(Debug)]
pub enum PresentationPoolError {
    CapacityTooLarge,
    Allocation(TryReserveError),
}

impl std::fmt::Display for PresentationPoolError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CapacityTooLarge => {
                formatter.write_str("presentation pool capacity exceeds the handle index range")
            }
            Self::Allocation(error) => {
                write!(
                    formatter,
                    "could not reserve presentation pool storage: {error}"
                )
            }
        }
    }
}

impl std::error::Error for PresentationPoolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CapacityTooLarge => None,
            Self::Allocation(error) => Some(error),
        }
    }
}

impl From<TryReserveError> for PresentationPoolError {
    fn from(error: TryReserveError) -> Self {
        Self::Allocation(error)
    }
}

#[derive(Debug)]
struct Slot<T> {
    generation: u64,
    value: Option<T>,
}

/// Fixed-capacity storage for transient effects, UI feedback, or other
/// presentation state that may be dropped when the pool is full.
///
/// Construction reserves all slot and free-list storage. Insertion, lookup,
/// iteration, and removal do not grow those buffers. Full pools reject new
/// values and count each rejection; gameplay state should not be stored here.
pub struct PresentationPool<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    active: usize,
    high_water: usize,
    rejected_insertions: u64,
}

/// A point-in-time count of a presentation pool's bounded storage use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationPoolStats {
    pub capacity: usize,
    pub active: usize,
    pub high_water: usize,
    #[serde(rename = "overflows")]
    pub rejected_insertions: u64,
}

impl<T> PresentationPool<T> {
    /// Reserve a fixed number of slots. Capacity zero is valid and rejects all
    /// insertions. Allocation failure is returned before the pool is created.
    pub fn new(capacity: usize) -> Result<Self, PresentationPoolError> {
        if capacity > u32::MAX as usize {
            return Err(PresentationPoolError::CapacityTooLarge);
        }
        let mut slots = Vec::new();
        slots.try_reserve_exact(capacity)?;
        let mut free = Vec::new();
        free.try_reserve_exact(capacity)?;
        for index in 0..capacity {
            slots.push(Slot {
                generation: 1,
                value: None,
            });
            free.push((capacity - index - 1) as u32);
        }
        Ok(Self {
            slots,
            free,
            active: 0,
            high_water: 0,
            rejected_insertions: 0,
        })
    }

    /// Insert a value, returning it unchanged when the fixed pool is full.
    pub fn insert(&mut self, value: T) -> Result<PresentationHandle, T> {
        let Some(index) = self.free.pop() else {
            self.rejected_insertions = self.rejected_insertions.saturating_add(1);
            return Err(value);
        };
        let slot = &mut self.slots[index as usize];
        debug_assert!(slot.value.is_none());
        slot.value = Some(value);
        self.active += 1;
        self.high_water = self.high_water.max(self.active);
        Ok(PresentationHandle {
            index,
            generation: slot.generation,
        })
    }

    pub fn get(&self, handle: PresentationHandle) -> Option<&T> {
        self.slot(handle)?.value.as_ref()
    }

    pub fn get_mut(&mut self, handle: PresentationHandle) -> Option<&mut T> {
        self.slot_mut(handle)?.value.as_mut()
    }

    /// Remove a value and invalidate its handle before the slot can be reused.
    pub fn remove(&mut self, handle: PresentationHandle) -> Option<T> {
        let slot = self.slot_mut(handle)?;
        let value = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.free.push(handle.index);
        self.active -= 1;
        Some(value)
    }

    /// Visit live values and their handles without allocating.
    pub fn iter(&self) -> impl Iterator<Item = (PresentationHandle, &T)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.value.as_ref().map(|value| {
                (
                    PresentationHandle {
                        index: index as u32,
                        generation: slot.generation,
                    },
                    value,
                )
            })
        })
    }

    pub fn stats(&self) -> PresentationPoolStats {
        PresentationPoolStats {
            capacity: self.slots.len(),
            active: self.active,
            high_water: self.high_water,
            rejected_insertions: self.rejected_insertions,
        }
    }

    pub fn clear(&mut self) {
        self.free.clear();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.value.take().is_some() {
                slot.generation = slot.generation.wrapping_add(1).max(1);
            }
            self.free.push(index as u32);
        }
        self.active = 0;
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.value.as_ref().is_some_and(|value| !keep(value)) {
                slot.value = None;
                slot.generation = slot.generation.wrapping_add(1).max(1);
                self.free.push(index as u32);
                self.active -= 1;
            }
        }
    }

    fn slot(&self, handle: PresentationHandle) -> Option<&Slot<T>> {
        let slot = self.slots.get(handle.index as usize)?;
        (slot.generation == handle.generation && slot.value.is_some()).then_some(slot)
    }

    fn slot_mut(&mut self, handle: PresentationHandle) -> Option<&mut Slot<T>> {
        let slot = self.slots.get_mut(handle.index as usize)?;
        (slot.generation == handle.generation && slot.value.is_some()).then_some(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_overflow_and_reports_bounded_usage() {
        let mut pool = PresentationPool::new(2).unwrap();
        let first = pool.insert("spark").unwrap();
        let second = pool.insert("flash").unwrap();
        assert_eq!(pool.insert("extra"), Err("extra"));
        assert_eq!(pool.get(first), Some(&"spark"));
        assert_eq!(pool.get(second), Some(&"flash"));
        assert_eq!(
            pool.stats(),
            PresentationPoolStats {
                capacity: 2,
                active: 2,
                high_water: 2,
                rejected_insertions: 1,
            }
        );
    }

    #[test]
    fn removal_and_clear_invalidate_stale_handles() {
        let mut pool = PresentationPool::new(1).unwrap();
        let stale = pool.insert(10).unwrap();
        assert_eq!(pool.remove(stale), Some(10));
        let current = pool.insert(20).unwrap();
        assert_ne!(stale, current);
        assert_eq!(pool.get(stale), None);
        assert_eq!(pool.get_mut(current).map(|value| *value = 21), Some(()));
        assert_eq!(pool.get(current), Some(&21));
        pool.clear();
        assert_eq!(pool.get(current), None);
        assert_eq!(pool.stats().active, 0);
        assert_eq!(pool.stats().high_water, 1);
    }

    #[test]
    fn zero_capacity_is_a_valid_disabled_pool() {
        let mut pool = PresentationPool::<u8>::new(0).unwrap();
        assert_eq!(pool.insert(1), Err(1));
        assert_eq!(pool.stats().rejected_insertions, 1);
    }
}
