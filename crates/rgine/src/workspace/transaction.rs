//! Cooperating readers hold a shared lock across the complete source snapshot.
//! Stage in memory, then journal originals before replacing individual files.
use super::*;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
struct Pending {
    operation: String,
    request: Value,
    result: Value,
    batch: Batch,
    originals: BTreeMap<String, Option<String>>,
}

fn receipt(dir: &Path, operation: &str) -> Result<PathBuf> {
    ensure!(
        !operation.is_empty()
            && operation.len() <= 96
            && operation
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "invalid operation ID"
    );
    let path = dir.join(format!("edit-{operation}.json"));
    ensure!(!path.is_symlink(), "invalid operation path");
    Ok(path)
}

impl Pending {
    fn finish(&self, dir: &Path) -> Result<()> {
        let journal = receipt(dir, &self.operation)?;
        atomic_write(
            &journal,
            &serde_json::to_vec(&json!({
                "request":self.request,"result":self.result,"committed":true
            }))?,
        )?;
        fs::remove_file(dir.join("pending.json"))?;
        Ok(())
    }
}

impl Workspace {
    pub fn snapshot<T>(&self, mut read: impl FnMut() -> Result<T>) -> Result<T> {
        let dir = self.0.join(".rgine/transactions");
        let path = dir.join("edit.lock");
        // Read-only projects need no generated directory. If a first writer
        // appeared during the read, discard the speculative snapshot.
        if !path.try_exists()? {
            let result = read();
            if !path.try_exists()? {
                return result;
            }
        }
        ensure!(
            !path.is_symlink() && dir.canonicalize()? == dir,
            "invalid lock path"
        );
        let lock = fs::File::open(path)?;
        lock.lock_shared()?;
        ensure!(
            !dir.join("pending.json").try_exists()?,
            "interrupted edit, retry apply or run rgine recover"
        );
        read()
    }

    pub fn read_project(&self, previous: Option<&Project>) -> Result<Project> {
        crate::model_import::read(self, previous, &crate::jobs::Progress::default(), |name| {
            Ok(fs::read(self.source(name)?)?.into())
        })
    }

    fn write_lock(&self) -> Result<(PathBuf, fs::File)> {
        let dir = self.artifacts()?.join("transactions");
        let path = dir.join("edit.lock");
        ensure!(!path.is_symlink(), "invalid lock path");
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        lock.lock()?;
        Ok((dir, lock))
    }

    fn edit_path(&self, name: &str) -> Result<PathBuf> {
        let path = self.0.join(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => ensure!(
                metadata.is_file() && self.source(name)? == path,
                "invalid edit target {name}"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => ensure!(
                path.parent() == Some(self.0.as_path()),
                "invalid new edit target {name}"
            ),
            Err(error) => return Err(error.into()),
        }
        ensure!(
            !path.starts_with(self.0.join(".rgine")),
            "invalid edit target {name}"
        );
        Ok(path)
    }

    pub fn recover(&self) -> Result<Value> {
        let (dir, _lock) = self.write_lock()?;
        self.recover_locked(&dir)
    }

    fn recover_locked(&self, dir: &Path) -> Result<Value> {
        let path = dir.join("pending.json");
        ensure!(!path.is_symlink(), "invalid pending path");
        if !path.try_exists()? {
            return Ok(json!({"status":"clean"}));
        }
        let pending: Pending = serde_json::from_slice(&fs::read(&path)?)?;
        let journal = receipt(dir, &pending.operation)?;
        // Never trust a journal's list of write targets. Re-derive it from the
        // registered documents and verify both revisions before touching disk.
        let original =
            crate::model_import::read(self, None, &crate::jobs::Progress::default(), |name| {
                if let Some(Some(bytes)) = pending.originals.get(name) {
                    return Ok(bytes.as_bytes().into());
                }
                Ok(fs::read(self.source(name)?)?.into())
            })?;
        let candidate = self.candidate(
            &original,
            &pending.batch,
            pending.request.get("batch").is_none(),
        )?;
        ensure!(
            candidate.report == pending.result
                && candidate.files.keys().eq(pending.originals.keys()),
            "recovery conflict, project or journal changed"
        );
        let mut restore = Vec::new();
        let mut complete = true;
        for (name, after) in &candidate.files {
            let file = self.edit_path(name)?;
            let before = pending.originals[name].as_deref().map(str::as_bytes);
            let current = read_optional(&file)?;
            ensure!(
                current.as_deref() == Some(after) || current.as_deref() == before,
                "recovery conflict at {name}, preserve the external edit"
            );
            if current.as_deref() != Some(after) {
                complete = false;
            }
            if current.as_deref() != before {
                restore.push((file, before, after));
            }
        }
        if complete {
            pending.finish(dir)?;
            return Ok(json!({"status":"committed","revision":candidate.report["nextRevision"]}));
        }
        ensure!(
            !journal.try_exists()?,
            "recovery conflict, committed receipt exists"
        );
        for (file, before, after) in restore {
            ensure!(
                fs::read(&file)? == *after,
                "recovery conflict at {}",
                file.display()
            );
            if let Some(before) = before {
                atomic_write(&file, before)?;
            } else {
                fs::remove_file(&file)?;
            }
        }
        fs::remove_file(path)?;
        Ok(json!({"status":"rolledBack","revision":original.revision}))
    }

    pub(super) fn commit(
        &self,
        request: Value,
        operation: &str,
        revision: &str,
        expected: Option<&str>,
        batch: Batch,
    ) -> Result<Value> {
        let (dir, _lock) = self.write_lock()?;
        let journal = receipt(&dir, operation)?;
        self.recover_locked(&dir)?;
        if journal.try_exists()? {
            let record: Value = serde_json::from_slice(&fs::read(&journal)?)?;
            ensure!(record["request"] == request, "operation ID already used");
            if record["committed"] == true
                || record["result"]["nextRevision"] == self.read_project(None)?.revision
            {
                return Ok(record["result"].clone());
            }
        }
        let project = self.read_project(None)?;
        ensure!(
            revision == project.revision,
            "revision conflict: inspect project again"
        );
        let candidate = self.candidate(&project, &batch, expected.is_none())?;
        if let Some(next) = expected {
            ensure!(
                candidate.report["nextRevision"] == next,
                "planned nextRevision mismatch"
            );
        }
        let mut originals = BTreeMap::new();
        for name in candidate.files.keys() {
            let path = self.edit_path(name)?;
            let original = project
                .sources
                .get(name)
                .map(|bytes| std::str::from_utf8(bytes).map(str::to_owned))
                .transpose()?;
            ensure!(
                original.is_some() || !path.try_exists()?,
                "import conflicts with {name}"
            );
            originals.insert(name.clone(), original);
        }
        let pending = Pending {
            operation: operation.into(),
            request,
            result: candidate.report,
            batch,
            originals,
        };
        ensure!(
            self.read_project(Some(&project))?.revision == revision,
            "revision conflict before commit"
        );
        atomic_write(&dir.join("pending.json"), &serde_json::to_vec(&pending)?)?;
        let write = || -> Result<()> {
            for (name, after) in &candidate.files {
                let path = self.edit_path(name)?;
                let before = pending.originals[name].as_deref().map(str::as_bytes);
                ensure!(
                    read_optional(&path)?.as_deref() == before,
                    "revision conflict at {name}"
                );
                if before != Some(after) {
                    persist(&path, after, before.is_none())?;
                }
            }
            ensure!(
                self.read_project(Some(&project))?.revision == pending.result["nextRevision"],
                "revision conflict during commit"
            );
            pending.finish(&dir)
        };
        if let Err(error) = write() {
            let recovery = self
                .recover_locked(&dir)
                .with_context(|| format!("commit failed: {error:#}"))?;
            if recovery["status"] != "committed" {
                return Err(error);
            }
        }
        Ok(pending.result)
    }
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}
