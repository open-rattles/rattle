// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! `db`: an embedded SQL database in one file, written in Rattle with no C
//! library. Issue #281.
//!
//! ```text
//! let mut db = Database::open(Path::new("shop.db"))?;
//! db.execute("CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT NOT NULL)", &[])?;
//! db.execute("INSERT INTO item VALUES (?, ?)", &[Value::Int(1), Value::Text("tea".into())])?;
//! let found = db.execute("SELECT name FROM item WHERE id = ?", &[Value::Int(1)])?;
//! ```
//!
//! Owns: the values (`value`), SQL text to a statement (`parse`), running
//! it on the tables in memory (`engine`), the file's bytes (`file`), and
//! the file on the disk with its commits (`store`). Never absorbs: a
//! server or a network protocol (the `postgres` crate speaks to one).
//!
//! The properties it keeps, tested in `tests.rs`:
//! - SQL is CREATE TABLE (INTEGER and TEXT columns, PRIMARY KEY, NOT
//!   NULL), DROP TABLE, INSERT, SELECT (WHERE, ORDER BY, LIMIT, OFFSET,
//!   `count(*)`), UPDATE and DELETE; anything else, and anything after the
//!   statement, is an error;
//! - values from the program go in only as `?` parameters, one for each,
//!   and are data however they read;
//! - typing is strict: a value that does not fit its column, a NULL in a
//!   NOT NULL column and a repeated primary key are refused;
//! - NULL is unknown: a comparison with it is unknown and WHERE keeps only
//!   rows whose condition is true; overflow and division by zero are
//!   errors, never a wrong number;
//! - a statement is all or nothing, and a transaction too: a failed
//!   statement changes nothing, and ROLLBACK forgets every change since
//!   BEGIN;
//! - what committed is in the file when `execute` returns, and is there
//!   when it opens again; a file that is cut short or damaged anywhere is
//!   refused whole, and a failed commit leaves the old file.
//!
//! Each commit writes the whole file, and the whole database is held in
//! memory: it fits an app's own data, not a data warehouse. One process
//! at a time opens a file.

pub mod engine;
pub mod file;
pub mod parse;
pub mod store;
pub mod value;
#[cfg(test)]
mod tests;
