use anyhow::{Result, ensure};
use rgine_runtime::saves::Saves;
use serde_json::Value;
use std::{fs, path::Path};

const VERSION: u32 = 1;

pub struct NativeCheckpoint {
    saves: Saves,
    loaded: Option<Value>,
}

impl NativeCheckpoint {
    pub fn open(root: &Path, save_id: Option<&str>) -> Result<Option<Self>> {
        let Some(save_id) = save_id else {
            return Ok(None);
        };
        fs::create_dir_all(root)?;
        let hash = blake3::hash(save_id.as_bytes());
        let path = root.join(format!("{}.sqlite", &hash.to_hex()[..32]));
        let saves = Saves::open(&path)?;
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
