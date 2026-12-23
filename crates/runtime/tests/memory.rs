//! Memory that a running game holds must return to its level.
use anyhow::{Result, bail};
use rgine_runtime::{Input, Project, Session};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

thread_local!(static LIVE: Cell<i64> = const { Cell::new(0) });

struct Counter;

fn add(bytes: i64) {
    LIVE.with(|live| live.set(live.get() + bytes));
}

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size() as i64);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        add(-(layout.size() as i64));
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        add(size as i64 - layout.size() as i64);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static COUNTER: Counter = Counter;

fn game(body: &str) -> Result<Session> {
    let project = Project::read(|path| {
        Ok(match path {
            "game.toml" => br#"version = 1
name = "Memory"
description = "Hold script memory"
entry = "room"
actions = []
[scenes]
room = "room.json"
"#
            .to_vec(),
            "room.json" => br#"{"version":1,"id":"room","script":"room.rhai"}"#.to_vec(),
            "room.rhai" => format!(
                "fn update(state, event) {{
                    if event.phase == \"enter\" {{ return #{{state: state}}; }}
                    {body}
                }}"
            )
            .into_bytes(),
            _ => bail!("unexpected source {path}"),
        })
    })?;
    Session::start(project, 1)
}

#[test]
fn a_cyclic_script_is_rejected_and_leaks_nothing() -> Result<()> {
    // Each cycle holds an array of about 64 KiB.
    let block = "let node = #{data: []}; node.data.pad(4000, 0); node.next = || node;";
    for (end, message) in [
        ("#{state: state}", "node holds a closure that captures it"),
        ("#{state: node}", "invalid update result"),
        ("throw \"stop\";", "stop"),
        ("loop { }", "Too many operations"),
    ] {
        let mut game = game(&format!("{block} {end}"))?;
        let mut fail = |times| {
            for _ in 0..times {
                let error = game.step(&Input::default()).unwrap_err().to_string();
                assert!(error.contains(message), "{error}");
            }
        };
        fail(5);
        let before = LIVE.get();
        fail(50);
        assert!(LIVE.get() - before < 4096, "{end}: {}", LIVE.get() - before);
    }
    Ok(())
}
