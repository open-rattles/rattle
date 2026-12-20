//! The browser console as a `ui_state::devtools` sink. `start` attaches
//! `Console`, so whatever a component logs is queued here; after the first
//! render and after each event, `ui.js` calls `ui_log` and hands every
//! record to the page's console (or to `mount`'s `log` option).
//!
//! Owns the queue and its frame, `[[level, source, message], ...]`. Never
//! absorbs writing to the console, which stays in JavaScript: `ui.js`
//! passes the source and message as `%s` arguments, so no text a component
//! logs is read as a console format.

use json::Value;
use std::cell::RefCell;
use ui_state::devtools::{Record, Sink};

thread_local! {
    static QUEUE: RefCell<Vec<Record>> = const { RefCell::new(Vec::new()) };
}

/// Queues each record for the page's console.
pub struct Console;

impl Sink for Console {
    fn write(&mut self, record: &Record) {
        QUEUE.with_borrow_mut(|queue| queue.push(record.clone()));
    }
}

/// Every queued record, oldest first, as the frame `ui_log` sends. `None`
/// when there is nothing to send.
pub fn take() -> Option<Value> {
    let records = QUEUE.take();
    if records.is_empty() {
        return None;
    }
    let line = |r: Record| {
        Value::Array(vec![
            Value::String(r.level.name().to_owned()),
            Value::String(r.source),
            Value::String(r.message),
        ])
    };
    Some(Value::Array(records.into_iter().map(line).collect()))
}
