//! Pollable native bundle playback. Only immutable media crosses the worker boundary.
use crate::{
    AssetRequest, DecodeRequest, DecodedMedia, Defect, Input, LoggedError, Project, ReplayDriver,
    Scenario, Session, Sources, StreamIndex, run_scenario,
};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError},
    },
    task::Poll,
    thread,
    time::{Duration, Instant},
};

enum Work {
    Read(Vec<(String, blake3::Hash)>),
    Decode(Vec<(String, blake3::Hash, Arc<[u8]>)>),
    Preload(Vec<(String, blake3::Hash)>),
}

enum Batch {
    Verified(Sources),
    Decoded(Vec<(String, blake3::Hash, DecodedMedia)>),
    Preloaded(Sources, Vec<(String, blake3::Hash, DecodedMedia)>),
}

struct Job {
    work: Work,
    cancelled: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    reply: SyncSender<Result<(Batch, Duration)>>,
}

type Reader = dyn Fn(blake3::Hash) -> Result<Arc<[u8]>> + Send + Sync;

// The OS schedules these short-lived workers. Keep the result order tied to
// the request, not to the order in which reads or decodes finish.
fn parallel_map<T: Send>(len: usize, work: impl Fn(usize) -> Result<T> + Sync) -> Result<Vec<T>> {
    let workers = thread::available_parallelism().map_or(1, |count| count.get());
    parallel_map_with_workers(len, workers, work)
}

fn parallel_map_with_workers<T: Send>(
    len: usize,
    available: usize,
    work: impl Fn(usize) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    fn run<T>(
        len: usize,
        next: &AtomicUsize,
        sender: &mpsc::Sender<(usize, Result<T>)>,
        work: &(impl Fn(usize) -> Result<T> + Sync),
    ) {
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= len {
                break;
            }
            let _ = sender.send((index, work(index)));
        }
    }
    let workers = available.max(1).min(len);
    if workers <= 1 {
        return (0..len).map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel();
    thread::scope(|scope| -> Result<()> {
        for _ in 1..workers {
            let sender = sender.clone();
            let next = &next;
            let work = &work;
            thread::Builder::new()
                .name("rgine-assets".into())
                .spawn_scoped(scope, move || run(len, next, &sender, work))?;
        }
        run(len, &next, &sender, &work);
        Ok(())
    })?;
    drop(sender);
    let mut results = (0..len).map(|_| None).collect::<Vec<_>>();
    for (index, result) in receiver {
        results[index] = Some(result);
    }
    results
        .into_iter()
        .map(|result| result.context("asset worker stopped")?)
        .collect()
}

#[cfg(test)]
mod parallel_tests {
    use super::*;

    #[test]
    fn independent_assets_overlap_and_results_keep_request_order() -> Result<()> {
        let (release, wait) = mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        let results = parallel_map_with_workers(2, 2, |index| {
            if index == 0 {
                wait.lock().unwrap().recv_timeout(Duration::from_secs(2))?;
            } else {
                release.send(())?;
            }
            Ok(index)
        })?;
        assert_eq!(results, [0, 1]);
        Ok(())
    }
}

impl Job {
    fn run(&self, read: &Reader) -> Result<Batch> {
        let check = || {
            ensure!(!self.cancelled.load(Ordering::Relaxed), "load cancelled");
            Ok::<_, anyhow::Error>(())
        };
        let load = |files: &[(String, blake3::Hash)]| {
            let mut batch = Sources::new();
            let loaded = parallel_map(files.len(), |index| {
                let (path, digest) = &files[index];
                check()?;
                let bytes = read(*digest).with_context(|| format!("loading {path}"))?;
                check()?;
                ensure!(
                    blake3::hash(&bytes) == *digest,
                    "content hash mismatch for {path}"
                );
                self.done.fetch_add(1, Ordering::Relaxed);
                Ok((path.clone(), bytes))
            })?;
            for (path, bytes) in loaded {
                batch.insert(path, bytes);
            }
            Ok(batch)
        };
        let decode = |path: &String, digest: &blake3::Hash, source: &[u8]| {
            check()?;
            let media = DecodedMedia::decode_verified(path, source)
                .with_context(|| format!("decoding {path}"))?;
            self.done.fetch_add(1, Ordering::Relaxed);
            Ok::<_, anyhow::Error>((path.clone(), *digest, media))
        };
        match &self.work {
            Work::Read(files) => load(files).map(Batch::Verified),
            Work::Decode(files) => parallel_map(files.len(), |index| {
                let (path, digest, source) = &files[index];
                decode(path, digest, source)
            })
            .map(Batch::Decoded),
            Work::Preload(files) => {
                let sources = load(files)?;
                let media_files = files
                    .iter()
                    .filter(|(path, _)| path.ends_with(".png") || path.ends_with(".rgm"))
                    .collect::<Vec<_>>();
                let media = parallel_map(media_files.len(), |index| {
                    let (path, digest) = media_files[index];
                    decode(path, digest, &sources[path])
                })?;
                Ok(Batch::Preloaded(sources, media))
            }
        }
    }
}

// A unique response channel per batch prevents a late result racing a retry.
// If a cancelled read is still unwinding and the queue is full, retain just
// the newest unsent job on the host and retry submission on the next poll.
struct Pending {
    unsent: Option<Job>,
    reply: Receiver<Result<(Batch, Duration)>>,
    cancelled: Arc<AtomicBool>,
    /// Files that the worker has finished, of all in the batch.
    done: Arc<AtomicUsize>,
    total: usize,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Pending {
    fn new(work: Work) -> Self {
        let (reply, receiver) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        let total = match &work {
            Work::Read(files) | Work::Preload(files) => files.len(),
            Work::Decode(files) => files.len(),
        };
        let job = Job {
            work,
            reply,
            cancelled: cancelled.clone(),
            done: done.clone(),
        };
        Self {
            unsent: Some(job),
            reply: receiver,
            cancelled,
            done,
            total,
        }
    }

    fn send(&mut self, worker: &SyncSender<Job>) -> Result<()> {
        if let Some(job) = self.unsent.take() {
            match worker.try_send(job) {
                Ok(()) => {}
                Err(TrySendError::Full(job)) => self.unsent = Some(job),
                Err(TrySendError::Disconnected(_)) => bail!("asset worker stopped"),
            }
        }
        Ok(())
    }
}

/// Counters cover batches delivered to this player, excluding startup documents.
/// Times cover worker processing only. Bytes exclude decoder scratch allocations.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counters {
    read_batches: u64,
    read_files: u64,
    read_bytes: u64,
    read_micros: u64,
    decode_batches: u64,
    decoded_files: u64,
    decoded_bytes: u64,
    decode_micros: u64,
    preload_batches: u64,
    preload_micros: u64,
    peak_staging_bytes: usize,
}

/// A native host can draw the last committed session while a tick is pending.
/// Poll at startup and after a pending step. Cancel or finish before stepping again.
pub struct BundlePlayer {
    game: Session,
    entered: bool,
    input: Option<Input>,
    pending: Option<Pending>,
    /// Where the bar of the current load stood when its batch began, and the
    /// part of the bar that the batch fills.
    share: [f32; 2],
    /// The scene's preload list loads here while ticks go on.
    preload: Option<(Vec<String>, Pending)>,
    worker: SyncSender<Job>,
    counters: Counters,
}

impl BundlePlayer {
    /// Read and compile the project documents on the caller, then move the
    /// reader to a background dispatcher for on-demand reads and decoding.
    pub fn open(
        index: &StreamIndex,
        seed: u32,
        read: impl Fn(blake3::Hash) -> Result<Arc<[u8]>> + Send + Sync + 'static,
    ) -> Result<Self> {
        let mut project = Project::bundle_documents(index, &mut |hash| read(hash))?;
        project.defer_decoding();
        let (worker, jobs) = mpsc::sync_channel::<Job>(1);
        thread::Builder::new()
            .name("rgine-assets".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let start = Instant::now();
                    let result = job.run(&read).map(|batch| (batch, start.elapsed()));
                    let _ = job.reply.send(result);
                }
            })?;
        Ok(Self {
            game: Session::initial(project, seed)?,
            entered: false,
            input: None,
            pending: None,
            share: [0.; 2],
            preload: None,
            worker,
            counters: Counters::default(),
        })
    }

    /// The tiers that the game runs on, known before its first tick.
    pub fn tiers(&self) -> crate::TierRange {
        self.game.project.manifest.tiers()
    }

    pub fn session(&self) -> Option<&Session> {
        self.entered.then_some(&self.game)
    }

    /// Choose the shown moment, as in [`Session::show_between`]. Returns
    /// whether anything moves there.
    pub fn show_between(&mut self, moment: f32) -> bool {
        self.game.show_between(moment);
        self.entered && self.game.in_motion()
    }

    /// How much of the pending load is done, from 0 to 1. A load can turn out to
    /// need more batches, so each one fills a part of what was left.
    pub fn progress(&self) -> Option<f32> {
        let pending = self.pending.as_ref()?;
        let done = pending.done.load(Ordering::Relaxed) as f32 / pending.total.max(1) as f32;
        Some(self.share[0] + self.share[1] * done.min(1.))
    }

    pub fn loading(&self) -> crate::Loading {
        self.game
            .project
            .manifest
            .loading
            .clone()
            .unwrap_or_default()
    }

    /// Report entries that the last tick dropped from a full pool.
    pub fn check_pools(&mut self) -> Result<()> {
        self.game.check_pools()
    }

    /// Report entries that the player itself dropped, such as native voices.
    pub fn pool_overflow(&mut self, pool: crate::Pool) {
        self.game.pool_overflow(pool);
    }

    pub fn track_gpu(&mut self, work: crate::GpuWork) {
        self.game.assets.track_gpu(work);
    }

    pub fn track_audio(&mut self, bytes: u64) {
        self.game.assets.track_audio(bytes);
    }

    pub fn write_log(&mut self, level: crate::Level, source: &str, message: &str) {
        self.game.write_log(level, source, message);
    }

    /// Release players record engine messages and skip script output.
    pub fn set_mode(&mut self, mode: crate::BuildMode) {
        self.game.set_mode(mode);
    }

    pub fn report(&self) -> Value {
        let mut report = json!(self.counters);
        report["workerCapacity"] =
            json!(thread::available_parallelism().map_or(1, |count| count.get()));
        report["stagingBytes"] = json!(self.game.project.transfer_bytes());
        report["pending"] = json!(self.pending.is_some());
        report
    }

    /// Discard the pending tick immediately. A running file read or codec
    /// finishes in isolation. A cancelled startup can be retried by polling.
    pub fn cancel(&mut self) {
        self.pending = None;
        self.share = [0.; 2];
        self.input = None;
        self.game.project.discard_transfers();
    }

    pub fn step(&mut self, input: &Input) -> Result<Poll<()>> {
        ensure!(
            self.entered && self.pending.is_none(),
            "asset load in progress"
        );
        self.finish_preload()?;
        self.share = [0.; 2];
        match self.game.step(input) {
            Ok(()) => {
                self.start_preload()?;
                Ok(Poll::Ready(()))
            }
            Err(error) => {
                self.schedule(error)?;
                self.input = Some(input.clone());
                Ok(Poll::Pending)
            }
        }
    }

    fn start_preload(&mut self) -> Result<()> {
        let wanted = self.game.preload_request();
        if self.preload.as_ref().map(|(paths, _)| paths.as_slice()) != wanted {
            self.preload = wanted.map(|paths| {
                let files = paths
                    .iter()
                    .map(|path| (path.clone(), self.game.project.source_hash(path)))
                    .collect();
                (paths.to_vec(), Pending::new(Work::Preload(files)))
            });
        }
        if let Some((_, pending)) = &mut self.preload {
            pending.send(&self.worker)?;
        }
        Ok(())
    }

    fn finish_preload(&mut self) -> Result<()> {
        let Some((_, pending)) = &self.preload else {
            return Ok(());
        };
        let result = match pending.reply.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => bail!("asset worker stopped"),
        };
        let supplied = result.and_then(|(batch, elapsed)| self.accept(batch, elapsed));
        if let Some((paths, _)) = self.preload.take() {
            self.game.finish_preload(&paths, supplied);
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Poll<()>> {
        self.resume(Duration::ZERO)
    }

    fn schedule(&mut self, error: anyhow::Error) -> Result<()> {
        let project = &self.game.project;
        let work = if let Some(request) = error.downcast_ref::<AssetRequest>() {
            Work::Read(
                request
                    .0
                    .iter()
                    .map(|path| (path.clone(), project.source_hash(path)))
                    .collect(),
            )
        } else if let Some(request) = error.downcast_ref::<DecodeRequest>() {
            Work::Decode(
                request
                    .0
                    .iter()
                    .map(|path| {
                        (
                            path.clone(),
                            project.source_hash(path),
                            project.sources[path].clone(),
                        )
                    })
                    .collect(),
            )
        } else {
            return Err(error);
        };
        let start = self.share[0] + self.share[1];
        // Decoding takes longer than reading from the disk.
        let part = match work {
            Work::Decode(_) => 0.8,
            _ => 0.3,
        };
        self.share = [start, (1. - start) * part];
        // The tick needs the worker now. The preload starts again later.
        self.preload = None;
        let mut pending = Pending::new(work);
        pending.send(&self.worker)?;
        self.pending = Some(pending);
        Ok(())
    }

    fn accept(&mut self, batch: Batch, elapsed: Duration) -> Result<()> {
        let project = &mut self.game.project;
        let stats = &mut self.counters;
        match batch {
            Batch::Verified(files) => {
                stats.read_batches += 1;
                stats.read_files += files.len() as u64;
                stats.read_bytes += files.values().map(|bytes| bytes.len() as u64).sum::<u64>();
                stats.read_micros += elapsed.as_micros() as u64;
                // The worker checked the entire batch against this immutable index.
                project.sources.extend(files);
            }
            Batch::Decoded(files) => {
                stats.decode_batches += 1;
                stats.decoded_files += files.len() as u64;
                stats.decode_micros += elapsed.as_micros() as u64;
                let before = project.transfer_bytes();
                for (path, digest, media) in files {
                    project.supply_decoded(&path, digest.to_hex().as_str(), media)?;
                }
                stats.decoded_bytes += (project.transfer_bytes() - before) as u64;
            }
            Batch::Preloaded(files, media) => {
                stats.preload_batches += 1;
                stats.preload_micros += elapsed.as_micros() as u64;
                project.sources.extend(files);
                for (path, digest, media) in media {
                    project.supply_decoded(&path, digest.to_hex().as_str(), media)?;
                }
            }
        }
        stats.peak_staging_bytes = stats.peak_staging_bytes.max(project.transfer_bytes());
        Ok(())
    }

    fn resume(&mut self, timeout: Duration) -> Result<Poll<()>> {
        let result = self.drive(timeout);
        if result.is_err() {
            self.cancel();
        }
        result
    }

    fn drive(&mut self, timeout: Duration) -> Result<Poll<()>> {
        if let Some(pending) = &mut self.pending {
            pending.send(&self.worker)?;
            let (batch, elapsed) = match pending.reply.recv_timeout(timeout) {
                Ok(result) => {
                    result.map_err(|error| Defect::new(Defect::ASSET, format!("{error:#}")))?
                }
                Err(RecvTimeoutError::Timeout) => return Ok(Poll::Pending),
                Err(RecvTimeoutError::Disconnected) => bail!("asset worker stopped"),
            };
            self.pending = None;
            self.accept(batch, elapsed)?;
        }
        let attempt = if !self.entered {
            self.game.enter()
        } else if let Some(input) = &self.input {
            self.game.step(input)
        } else {
            return Ok(Poll::Ready(()));
        };
        match attempt {
            Ok(()) => {
                self.entered = true;
                self.input = None;
                Ok(Poll::Ready(()))
            }
            Err(error) => {
                self.schedule(error)?;
                Ok(Poll::Pending)
            }
        }
    }

    // Headless replays sleep on the response channel between cancellation checks.
    fn wait(&mut self, mut check: impl FnMut() -> Result<()>) -> Result<()> {
        loop {
            check()?;
            if self.resume(Duration::from_millis(8))?.is_ready() {
                return Ok(());
            }
        }
    }

    pub fn replay(
        mut self,
        name: &str,
        scenario: &Scenario,
        mut progress: impl FnMut(u64, u64) -> Result<()>,
        observe: impl FnMut(&Session) -> Result<()>,
    ) -> Result<Value> {
        let total = scenario.steps.iter().map(|s| u64::from(s.ticks)).sum();
        self.wait(|| progress(0, total))
            .map_err(|error| LoggedError::attach(error, self.game.log()))?;
        let mut output = run_scenario(&mut self, name, scenario, progress, observe)?;
        output["bundleStreaming"] = self.report();
        Ok(output)
    }
}

impl ReplayDriver for BundlePlayer {
    fn advance(&mut self, input: &Input, check: impl FnMut() -> Result<()>) -> Result<()> {
        if self.step(input)?.is_pending() {
            self.wait(check)?;
        }
        Ok(())
    }

    fn current(&self) -> &Session {
        &self.game
    }

    fn check_pools(&mut self) -> Result<()> {
        self.game.check_pools()
    }
}
