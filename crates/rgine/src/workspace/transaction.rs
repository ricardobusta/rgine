//! Cooperating readers hold a shared lock across the complete source snapshot.
//! Stage in memory, then journal originals before replacing individual files.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
struct Pending {
    operation: String,
    request: Value,
    result: Value,
    batch: Batch,
    originals: BTreeMap<String, Option<String>>,
    /// Folders this edit adds, parents first.
    #[serde(default)]
    folders: Vec<String>,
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
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // Missing folders are created on commit. The nearest existing
                // one must be inside the project and not behind a link.
                let folder = path.ancestors().skip(1).find(|folder| folder.exists());
                ensure!(
                    folder.is_some_and(|folder| {
                        folder.starts_with(&self.0)
                            && folder.is_dir()
                            && folder.canonicalize().is_ok_and(|real| real == folder)
                    }),
                    "invalid new edit target {name}"
                );
            }
            Err(error) => return Err(error.into()),
        }
        ensure!(
            !path.starts_with(self.0.join(".rgine")),
            "invalid edit target {name}"
        );
        Ok(path)
    }

    pub(super) fn vacant(&self, name: &str) -> Result<()> {
        let path = self.edit_path(name)?;
        ensure!(fs::symlink_metadata(path).is_err(), "{name} already exists");
        Ok(())
    }

    /// Whether a file being moved has reached its new path.
    fn moved(&self, from: &str, to: &str) -> Result<bool> {
        let there = self.edit_path(to)?.exists();
        ensure!(
            self.edit_path(from)?.exists() != there,
            "recovery conflict moving {from} to {to}, keep one of the two files"
        );
        Ok(there)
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
        // The original revision also covers the bytes of a file already moved.
        let destinations: BTreeMap<_, _> = pending
            .batch
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::MoveFile { from, to } => Some((from.as_str(), to.as_str())),
                _ => None,
            })
            .collect();
        let original =
            crate::model_import::read(self, None, &crate::jobs::Progress::default(), |name| {
                if let Some(Some(bytes)) = pending.originals.get(name) {
                    return Ok(bytes.as_bytes().into());
                }
                let place = match destinations.get(name) {
                    Some(to) if !self.0.join(name).exists() => to,
                    _ => name,
                };
                Ok(fs::read(self.source(place)?)?.into())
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
            let after = after.as_deref();
            let current = read_optional(&file)?;
            ensure!(
                current.as_deref() == after || current.as_deref() == before,
                "recovery conflict at {name}, preserve the external edit"
            );
            if current.as_deref() != after {
                complete = false;
            }
            if current.as_deref() != before {
                restore.push((file, before, after));
            }
        }
        let mut returned = Vec::new();
        for (from, to) in &candidate.moves {
            if self.moved(from, to)? {
                returned.push((from, to));
            } else {
                complete = false;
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
                read_optional(&file)?.as_deref() == after,
                "recovery conflict at {}",
                file.display()
            );
            if let Some(before) = before {
                atomic_write(&file, before)?;
            } else {
                fs::remove_file(&file)?;
            }
        }
        for (from, to) in returned {
            fs::rename(self.edit_path(to)?, self.edit_path(from)?)?;
        }
        for folder in pending.folders.iter().rev() {
            // Keep a folder that something else has started to use.
            let _ = fs::remove_dir(self.0.join(folder));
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
                "{name} already exists"
            );
            originals.insert(name.clone(), original);
        }
        for to in candidate.moves.values() {
            self.vacant(to)?;
        }
        let mut folders = BTreeSet::new();
        for name in candidate.files.keys().chain(candidate.moves.values()) {
            let missing = Path::new(name).ancestors().skip(1);
            for folder in missing.take_while(|folder| !self.0.join(folder).exists()) {
                folders.insert(folder.to_string_lossy().into_owned());
            }
        }
        let pending = Pending {
            operation: operation.into(),
            request,
            result: candidate.report,
            batch,
            originals,
            folders: folders.into_iter().collect(),
        };
        ensure!(
            self.read_project(Some(&project))?.revision == revision,
            "revision conflict before commit"
        );
        atomic_write(&dir.join("pending.json"), &serde_json::to_vec(&pending)?)?;
        let write = || -> Result<()> {
            for folder in &pending.folders {
                fs::create_dir_all(self.0.join(folder))?;
            }
            for (from, to) in &candidate.moves {
                let (source, target) = (self.edit_path(from)?, self.edit_path(to)?);
                self.vacant(to)?;
                fs::rename(source, target)?;
            }
            for (name, after) in &candidate.files {
                let path = self.edit_path(name)?;
                let before = pending.originals[name].as_deref().map(str::as_bytes);
                ensure!(
                    read_optional(&path)?.as_deref() == before,
                    "revision conflict at {name}"
                );
                match after {
                    None => fs::remove_file(&path)?,
                    Some(after) if before != Some(after) => {
                        persist(&path, after, before.is_none())?;
                    }
                    Some(_) => {}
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
