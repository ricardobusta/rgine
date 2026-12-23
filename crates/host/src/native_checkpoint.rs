use crate::platform::{SaveSlots, Storage};
use anyhow::{Result, ensure};
use serde_json::Value;
#[cfg(feature = "sqlite")]
use std::{fs, path::PathBuf};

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
        Ok(Box::new(rgine_runtime::saves::Saves::open(&path)?))
    }
}

#[cfg(feature = "sqlite")]
impl SaveSlots for rgine_runtime::saves::Saves {
    fn load(&self, slot: &str) -> Result<Option<(u32, Value)>> {
        Self::load(self, slot)
    }

    fn replace(&mut self, slot: &str, version: u32, payload: &Value) -> Result<()> {
        Self::replace(self, slot, version, payload)
    }
}

impl NativeCheckpoint {
    pub fn open(storage: &dyn Storage, save_id: Option<&str>) -> Result<Option<Self>> {
        let Some(saves) = open_saves(storage, save_id)? else {
            return Ok(None);
        };
        let loaded = saves
            .load("checkpoint")?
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

    pub fn save(&mut self, payload: &Value) -> Result<()> {
        ensure!(
            payload.is_object() && serde_json::to_vec(payload)?.len() <= 256 * 1024,
            "invalid checkpoint payload"
        );
        self.saves.replace("checkpoint", VERSION, payload)
    }
}
