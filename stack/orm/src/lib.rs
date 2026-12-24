// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! `orm`: a statement as plain data, and the SQL and the values that ask a
//! database for exactly that. `src/sql.rt` has the proof.

pub mod statement;

#[cfg(test)]
mod tests;
