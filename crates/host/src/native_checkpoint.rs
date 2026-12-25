use crate::platform::{SaveSlots, Storage};
use anyhow::{Result, ensure};
#[cfg(feature = "sqlite")]
use rgine_runtime::saves::Saves;
use serde_json::Value;
#[cfg(feature = "sqlite")]
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
};

const SLOT: &str = "checkpoint";
const VERSION: u32 = 1;

pub struct NativeCheckpoint {
    saves: Box<dyn SaveSlots>,
    loaded: Option<Value>,
}

/// The slots of a game, or nothing for a project without a save id.
pub(crate) fn open_saves(
    storage: &dyn Storage,
    save_id: Option<&str>,
) -> Result<Option<Box<dyn SaveSlots>>> {
    save_id.map(|id| storage.open(id)).transpose()
}

/// One SQLite file per game in a folder.
#[cfg(feature = "sqlite")]
pub struct SqliteStorage(pub PathBuf);

#[cfg(feature = "sqlite")]
impl Storage for SqliteStorage {
    fn open(&self, save_id: &str) -> Result<Box<dyn SaveSlots>> {
        fs::create_dir_all(&self.0)?;
        let hash = blake3::hash(save_id.as_bytes());
        let path = self.0.join(format!("{}.sqlite", &hash.to_hex()[..32]));
        Ok(Box::new(SqliteSlots::new(Saves::open(&path)?)))
    }
}

/// Saves with a thread that stores checkpoints. Everything else uses the
/// database at once, after the thread is done.
#[cfg(feature = "sqlite")]
struct SqliteSlots {
    shared: Arc<Shared>,
    writer: Option<JoinHandle<()>>,
}

#[cfg(feature = "sqlite")]
struct Shared {
    saves: Mutex<Saves>,
    queue: Mutex<Queue>,
    changed: Condvar,
}

#[cfg(feature = "sqlite")]
struct Record {
    slot: String,
    version: u32,
    payload: Value,
}

#[cfg(feature = "sqlite")]
#[derive(Default)]
struct Queue {
    /// Only the newest record of a slot matters, so one place is enough.
    next: Option<Record>,
    writing: bool,
    closed: bool,
    failure: Option<anyhow::Error>,
}

#[cfg(feature = "sqlite")]
fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(feature = "sqlite")]
impl Shared {
    fn wait_while<'a>(
        &self,
        queue: MutexGuard<'a, Queue>,
        busy: fn(&mut Queue) -> bool,
    ) -> MutexGuard<'a, Queue> {
        self.changed
            .wait_while(queue, busy)
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn idle(&self) {
        drop(self.wait_while(lock(&self.queue), |queue| {
            queue.next.is_some() || queue.writing
        }));
    }

    /// Store records until the slots close and none is left.
    fn write(&self) {
        loop {
            let mut queue = self.wait_while(lock(&self.queue), |queue| {
                queue.next.is_none() && !queue.closed
            });
            let Some(record) = queue.next.take() else {
                return;
            };
            queue.writing = true;
            drop(queue);
            let result = lock(&self.saves).replace(&record.slot, record.version, &record.payload);
            let mut queue = lock(&self.queue);
            queue.writing = false;
            if let Err(error) = result {
                queue.failure = Some(error);
            }
            drop(queue);
            self.changed.notify_all();
        }
    }
}

#[cfg(feature = "sqlite")]
impl SqliteSlots {
    fn new(saves: Saves) -> Self {
        Self {
            shared: Arc::new(Shared {
                saves: Mutex::new(saves),
                queue: Mutex::default(),
                changed: Condvar::new(),
            }),
            writer: None,
        }
    }
}

#[cfg(feature = "sqlite")]
impl SaveSlots for SqliteSlots {
    fn load(&self, slot: &str) -> Result<Option<(u32, Value)>> {
        self.shared.idle();
        lock(&self.shared.saves).load(slot)
    }

    fn replace(&mut self, slot: &str, version: u32, payload: &Value) -> Result<()> {
        self.shared.idle();
        lock(&self.shared.saves).replace(slot, version, payload)
    }

    fn replace_later(&mut self, slot: &str, version: u32, payload: &Value) -> Result<()> {
        if self.writer.is_none() {
            let shared = self.shared.clone();
            let writer = std::thread::Builder::new().name("saves".into());
            let Ok(writer) = writer.spawn(move || shared.write()) else {
                return self.replace(slot, version, payload);
            };
            self.writer = Some(writer);
        }
        let mut queue = lock(&self.shared.queue);
        if queue.next.as_ref().is_some_and(|next| next.slot != slot) {
            queue = self.shared.wait_while(queue, |queue| queue.next.is_some());
        }
        queue.next = Some(Record {
            slot: slot.to_owned(),
            version,
            payload: payload.clone(),
        });
        drop(queue);
        self.shared.changed.notify_all();
        Ok(())
    }

    fn take_failure(&mut self) -> Option<anyhow::Error> {
        lock(&self.shared.queue).failure.take()
    }

    fn finish(&mut self) -> Result<()> {
        self.shared.idle();
        self.take_failure().map_or(Ok(()), Err)
    }
}

#[cfg(feature = "sqlite")]
impl Drop for SqliteSlots {
    fn drop(&mut self) {
        if let Some(writer) = self.writer.take() {
            lock(&self.shared.queue).closed = true;
            self.shared.changed.notify_all();
            drop(writer.join());
        }
    }
}

impl NativeCheckpoint {
    pub fn open(storage: &dyn Storage, save_id: Option<&str>) -> Result<Option<Self>> {
        let Some(saves) = open_saves(storage, save_id)? else {
            return Ok(None);
        };
        let loaded = saves
            .load(SLOT)?
            .map(|(version, payload)| {
                ensure!(
                    version == VERSION,
                    "newer checkpoint record or unsupported version"
                );
                ensure!(
                    payload.is_object() && serde_json::to_vec(&payload)?.len() <= 256 * 1024,
                    "invalid checkpoint payload"
                );
                Ok::<_, anyhow::Error>(payload)
            })
            .transpose()?;
        Ok(Some(Self { saves, loaded }))
    }

    pub fn take_loaded(&mut self) -> Option<Value> {
        self.loaded.take()
    }

    /// Store the checkpoint of a session, which has checked its size. The write
    /// may end after this returns. Its error then comes from `take_failure`.
    pub fn save(&mut self, payload: &Value) -> Result<()> {
        ensure!(payload.is_object(), "invalid checkpoint payload");
        self.saves.replace_later(SLOT, VERSION, payload)
    }

    pub fn take_failure(&mut self) -> Option<anyhow::Error> {
        self.saves.take_failure()
    }

    /// Wait until the last checkpoint is stored.
    pub fn finish(&mut self) -> Result<()> {
        self.saves.finish()
    }
}

#[cfg(all(test, feature = "sqlite"))]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checkpoints_are_stored_in_order_and_before_the_slots_close() -> Result<()> {
        let data = tempfile::tempdir()?;
        let storage = SqliteStorage(data.path().to_owned());
        let open = || NativeCheckpoint::open(&storage, Some("order")).map(Option::unwrap);
        let mut first = open()?;
        assert!(first.take_loaded().is_none());
        for n in 0..200 {
            first.save(&json!({"n":n}))?;
        }
        first.finish()?;
        assert_eq!(open()?.take_loaded(), Some(json!({"n":199})));
        for n in 200..400 {
            first.save(&json!({"n":n}))?;
        }
        drop(first);
        assert_eq!(open()?.take_loaded(), Some(json!({"n":399})));
        Ok(())
    }

    #[test]
    fn a_late_failure_is_reported_once_and_keeps_the_record() -> Result<()> {
        let data = tempfile::tempdir()?;
        let storage = SqliteStorage(data.path().to_owned());
        let mut slots = storage.open("late")?;
        slots.replace("checkpoint", 2, &json!({"n":2}))?;
        slots.replace_later("checkpoint", 1, &json!({"n":1}))?;
        assert!(slots.finish().unwrap_err().to_string().contains("newer"));
        slots.finish()?;
        slots.replace_later("other", 1, &json!({"n":3}))?;
        slots.replace_later("checkpoint", 2, &json!({"n":4}))?;
        // Reading waits for both writes.
        assert_eq!(slots.load("checkpoint")?, Some((2, json!({"n":4}))));
        assert_eq!(slots.load("other")?, Some((1, json!({"n":3}))));
        assert!(slots.take_failure().is_none());
        Ok(())
    }
}
