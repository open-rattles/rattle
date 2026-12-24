// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! The adapter for a PostgreSQL server.

use postgres::{Connection, Row, ToParam, TxStatus};

use super::{Answer, Backend, Error};
use crate::statement::{Dialect, Names, Places, Type, Value};

const DIALECT: Dialect = Dialect {
    names: Names::Quotes,
    places: Places::Dollar,
    orders_nulls: true,
    needs_where: false,
    bool_type: "BOOLEAN",
    int_type: "BIGINT",
    text_type: "TEXT",
};

struct Param<'a>(&'a Value);

impl ToParam for Param<'_> {
    fn to_param(&self) -> Option<String> {
        match self.0 {
            Value::Null(_) => None,
            Value::Bool(b) => b.to_param(),
            Value::Int(n) => n.to_param(),
            Value::Text(text) => text.to_param(),
        }
    }
}

fn database(error: postgres::Error) -> Error {
    Error::Database(Box::new(error))
}

fn cell(row: &Row, i: usize, ty: Type) -> Result<Value, postgres::Error> {
    let value = match ty {
        Type::Bool => row.get_bool(i)?.map(Value::Bool),
        Type::Int => row.get_i64(i)?.map(Value::Int),
        Type::Text => row.get_text(i)?.map(|text| Value::Text(text.to_string())),
    };
    Ok(value.unwrap_or(Value::Null(ty)))
}

impl Backend for Connection {
    fn dialect(&self) -> Dialect {
        DIALECT
    }

    fn run(&mut self, sql: &str, values: &[&Value], columns: &[Type]) -> Result<Answer, Error> {
        let params: Vec<Param> = values.iter().map(|value| Param(value)).collect();
        let params: Vec<&dyn ToParam> = params.iter().map(|param| param as &dyn ToParam).collect();
        let found = self.query(sql, &params).map_err(database)?;
        let mut rows = Vec::with_capacity(found.len());
        for row in &found {
            if row.len() != columns.len() {
                return Err(Error::Row(format!("{} columns, and not {}", row.len(), columns.len())));
            }
            let values = columns.iter().enumerate().map(|(i, ty)| cell(row, i, *ty));
            rows.push(values.collect::<Result<_, _>>().map_err(|error| Error::Row(error.to_string()))?);
        }
        Ok(Answer { changed: found.rows_affected().unwrap_or(0), rows })
    }

    /// PostgreSQL only warns of a `BEGIN` inside a transaction, so this looks first.
    fn begin(&mut self) -> Result<(), Error> {
        if self.tx_status() != TxStatus::Idle {
            return Err(Error::Database("a transaction is open already".into()));
        }
        self.query("BEGIN", &[]).map(|_| ()).map_err(database)
    }

    /// PostgreSQL answers the `COMMIT` of a failed transaction with `ROLLBACK`, and no error. It only warns of a
    /// `COMMIT` outside a transaction, so this looks first: the body may have ended it.
    fn commit(&mut self) -> Result<(), Error> {
        if self.tx_status() == TxStatus::Idle {
            return Err(Error::Database("no transaction is open".into()));
        }
        let answer = self.query("COMMIT", &[]).map_err(database)?;
        if answer.tag() == "ROLLBACK" {
            return Err(Error::Database("the transaction had failed, so nothing of it was kept".into()));
        }
        Ok(())
    }
}
