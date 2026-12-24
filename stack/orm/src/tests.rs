// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

mod parser;

use crate::statement::{Dialect, Names, Places};

pub(crate) const EMBEDDED: Dialect = Dialect {
    names: Names::Plain,
    places: Places::Question,
    orders_nulls: false,
    needs_where: false,
    bool_type: "INTEGER",
    int_type: "INTEGER",
    text_type: "TEXT",
};
