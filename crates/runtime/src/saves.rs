use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::Value;
use std::path::Path;

pub struct Saves(Connection);

impl Saves {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS slots(
            name TEXT PRIMARY KEY, version INTEGER NOT NULL, payload TEXT NOT NULL
        ); CREATE TABLE IF NOT EXISTS operations(
            slot TEXT NOT NULL, id TEXT NOT NULL, version INTEGER NOT NULL, response TEXT NOT NULL,
            PRIMARY KEY(slot,id)
        );",
        )?;
        Ok(Self(db))
    }

    pub fn load(&self, slot: &str) -> Result<Option<(u32, Value)>> {
        let row = self
            .0
            .query_row(
                "SELECT version,payload FROM slots WHERE name=?1",
                [slot],
                |row| Ok((row.get(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        row.map(|(version, payload)| Ok((version, serde_json::from_str(&payload)?)))
            .transpose()
    }

    /// Replace a complete checkpoint in one transaction without growing the
    /// operation receipt table used for read/modify/write requests.
    pub fn replace(&mut self, slot: &str, version: u32, payload: &Value) -> Result<()> {
        ensure!(!slot.is_empty() && version > 0, "invalid save transaction");
        let encoded = serde_json::to_string(payload)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = tx
            .query_row("SELECT version FROM slots WHERE name=?1", [slot], |row| {
                row.get::<_, u32>(0)
            })
            .optional()?;
        ensure!(
            old.is_none_or(|old| old <= version),
            "newer checkpoint record"
        );
        tx.execute(
            "INSERT INTO slots(name,version,payload) VALUES(?1,?2,?3)
            ON CONFLICT(name) DO UPDATE SET version=excluded.version,payload=excluded.payload",
            params![slot, version, encoded],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Serialize read/modify/write and deduplicate a retried operation in the same commit.
    pub fn transact(
        &mut self,
        slot: &str,
        operation: &str,
        version: u32,
        update: impl FnOnce(u32, Value) -> Result<Value>,
    ) -> Result<Value> {
        ensure!(
            !slot.is_empty() && !operation.is_empty() && version > 0,
            "invalid save transaction"
        );
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous = tx
            .query_row(
                "SELECT version,response FROM operations WHERE slot=?1 AND id=?2",
                params![slot, operation],
                |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        if let Some((saved_version, response)) = previous {
            ensure!(
                saved_version == version,
                "operation already used with another schema"
            );
            return Ok(serde_json::from_str(&response)?);
        }
        let row = tx
            .query_row(
                "SELECT version,payload FROM slots WHERE name=?1",
                [slot],
                |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let (old, payload) = row.unwrap_or_else(|| (0, "null".to_owned()));
        ensure!(old <= version, "save schema {old} is newer than {version}");
        let result = update(old, serde_json::from_str(&payload)?)?;
        let encoded = serde_json::to_string(&result)?;
        tx.execute(
            "INSERT INTO slots(name,version,payload) VALUES(?1,?2,?3)
            ON CONFLICT(name) DO UPDATE SET version=excluded.version,payload=excluded.payload",
            params![slot, version, encoded],
        )?;
        tx.execute(
            "INSERT INTO operations(slot,id,version,response) VALUES(?1,?2,?3,?4)",
            params![slot, operation, version, encoded],
        )?;
        tx.commit()?;
        Ok(result)
    }
}
