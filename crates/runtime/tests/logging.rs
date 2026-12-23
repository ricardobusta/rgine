//! Logging must not allocate while a release game plays.
use anyhow::Result;
use rgine_runtime::{BuildMode, Input, Project, Session};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    fs,
    path::PathBuf,
};

thread_local!(static ALLOCATIONS: Cell<u64> = const { Cell::new(0) });

struct Counter;

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static COUNTER: Counter = Counter;

const TICKS: u32 = 120;

/// Allocations of a game that runs `line` in every update.
fn allocations(line: &str, prepare: impl Fn(&mut Session)) -> Result<(u64, usize)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/failures");
    let mut starts = 0;
    let project = Project::read(|path| {
        let bytes = fs::read(root.join(path))?;
        if path != "stage.rhai" {
            return Ok(bytes);
        }
        let start = "fn update(state, event) {\n";
        let text = String::from_utf8(bytes)?;
        starts += text.matches(start).count();
        Ok(text.replace(start, &format!("{start}{line}\n")).into())
    })?;
    assert_eq!(starts, 1);
    let mut game = Session::start(project, 7)?;
    prepare(&mut game);
    let mut cursor = 0;
    let mut play = |ticks| -> Result<()> {
        for _ in 0..ticks {
            game.step(&Input::default())?;
            // Players read the log on every frame.
            game.log().follow(&mut cursor).for_each(drop);
        }
        Ok(())
    };
    play(TICKS)?;
    let before = ALLOCATIONS.get();
    play(TICKS)?;
    let count = ALLOCATIONS.get() - before;
    Ok((count, game.log().records().len()))
}

#[test]
fn release_logging_allocates_nothing_per_frame() -> Result<()> {
    let release = |game: &mut Session| game.set_mode(BuildMode::Release);
    let (silent, _) = allocations("", Session::disable_script_log)?;
    assert_eq!(allocations("", release)?.0, silent);

    // Script output that a release build drops costs no more than other calls.
    let line = r#"let n = event.seed; print("text"); print(n); debug("text"); debug(n);"#;
    let (without, _) = allocations(
        "let n = event.seed; abs(n); abs(n); abs(n); abs(n);",
        release,
    )?;
    assert_eq!(allocations(line, release)?.0, without);
    let (printed, records) = allocations(line, |_| {})?;
    assert!(printed > without && records > 0, "the probe must print");
    Ok(())
}
