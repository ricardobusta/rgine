//! Rgine addition: find captured variables that outlive a script call.
//!
//! A closure shares the variables it captures. A closure stored in one of them
//! forms a reference cycle that is never freed.
use crate::{Dynamic, Identifier, Locked, Position, Shared};
use std::cell::RefCell;
use std::mem;
use std::rc::Weak;

struct Capture {
    value: Weak<Locked<Dynamic>>,
    name: Identifier,
    position: Position,
}

thread_local! {
    static CAPTURES: RefCell<Option<Vec<Capture>>> = const { RefCell::new(None) };
}

/// Remember a variable that a closure just started to share.
pub(crate) fn record(value: &Dynamic, name: &str, position: Position) {
    CAPTURES.with_borrow_mut(|captures| {
        if let (Some(captures), Some(shared)) = (captures, value.shared_cell()) {
            captures.push(Capture {
                value: Shared::downgrade(shared),
                name: name.into(),
                position,
            });
        }
    });
}

/// _(internals)_ Run `call`, then release every captured variable that is still alive.
/// Returns the name and position of the first one with the result.
///
/// `call` must not return or store a script value. Every capture that survives
/// it is then part of a reference cycle. Calls do not nest.
pub fn release_captures<T>(call: impl FnOnce() -> T) -> (T, Option<(Identifier, Position)>) {
    CAPTURES.set(Some(Vec::new()));
    let result = call();
    let captures = CAPTURES.take().unwrap_or_default();
    let mut first = None;
    for capture in captures {
        if let Some(cell) = capture.value.upgrade() {
            // Drop the content after the borrow ends, because it can own the cell.
            let content = cell.try_borrow_mut().map(|mut value| mem::take(&mut *value));
            drop(content);
            first.get_or_insert((capture.name, capture.position));
        }
    }
    (result, first)
}
