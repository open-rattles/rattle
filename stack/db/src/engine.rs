// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! Running a statement on the tables in memory. Pure.
//!
//! A statement is all or nothing: it works on a copy of the one table it
//! changes and puts the copy in only when every row succeeded, so a
//! failed INSERT of many rows, or an UPDATE that breaks a key half way,
//! leaves the table as it was.
//!
//! NULL is unknown, as in SQL: a comparison with NULL is unknown, and
//! WHERE keeps a row only when its condition is true. Arithmetic that
//! overflows, or divides by zero, is an error, never a wrong number.

use std::collections::{BTreeMap, BTreeSet};

use crate::parse::{ColumnDef, Expr, Op, Pick, Statement};
use crate::value::Value;

/// The most rows one table may hold.
pub const MAX_ROWS: usize = 10_000_000;

/// One table.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub columns: Vec<ColumnDef>,
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    fn column(&self, name: &str) -> Result<usize, String> {
        self.columns.iter().position(|c| c.name == name).ok_or_else(|| format!("no column {name}"))
    }

    /// Whether every row fits its columns: the type, NOT NULL, and a
    /// primary key that no two rows share.
    pub fn check(&self) -> Result<(), String> {
        let mut keys: Vec<BTreeSet<&Value>> = vec![BTreeSet::new(); self.columns.len()];
        for row in &self.rows {
            if row.len() != self.columns.len() {
                return Err("a row has the wrong number of values".into());
            }
            for (i, (value, column)) in row.iter().zip(&self.columns).enumerate() {
                if !value.fits(column.ty) {
                    return Err(format!("column {}: {} does not fit {:?}", column.name, shown(value), column.ty));
                }
                if column.not_null && *value == Value::Null {
                    return Err(format!("column {} may not be NULL", column.name));
                }
                if column.primary_key && !keys[i].insert(value) {
                    return Err(format!("column {}: {} is there already", column.name, shown(value)));
                }
            }
        }
        Ok(())
    }
}

fn shown(value: &Value) -> String {
    match value {
        Value::Null => "NULL".into(),
        Value::Int(n) => n.to_string(),
        Value::Text(t) => format!("'{}'", t.replace('\'', "''")),
    }
}

/// The tables by name.
pub type Tables = BTreeMap<String, Table>;

/// What a statement gives back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// The names of the columns a SELECT returns.
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// How many rows an INSERT, UPDATE or DELETE changed.
    pub changed: usize,
}

/// The value of `expr` on `row`; `None` where no row is in scope (VALUES,
/// LIMIT, OFFSET), where naming a column is an error.
fn eval(expr: &Expr, table: &Table, row: Option<&[Value]>, params: &[Value]) -> Result<Value, String> {
    Ok(match expr {
        Expr::Value(v) => v.clone(),
        Expr::Param(i) => params.get(*i).cloned().ok_or("a parameter is missing")?,
        Expr::Column(name) => match row {
            Some(row) => row[table.column(name)?].clone(),
            None => return Err(format!("{name}: no column can be named here")),
        },
        Expr::Not(inner) => Value::of_truth(eval(inner, table, row, params)?.truth()?.map(|b| !b)),
        Expr::Neg(inner) => match eval(inner, table, row, params)? {
            Value::Null => Value::Null,
            Value::Int(n) => Value::Int(n.checked_neg().ok_or("an integer overflowed")?),
            Value::Text(_) => return Err("can't negate text".into()),
        },
        Expr::IsNull(inner, negated) => Value::of_truth(Some((eval(inner, table, row, params)? == Value::Null) != *negated)),
        Expr::Binary(Op::And, a, b) => {
            let (a, b) = (eval(a, table, row, params)?.truth()?, eval(b, table, row, params)?.truth()?);
            Value::of_truth(match (a, b) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            })
        }
        Expr::Binary(Op::Or, a, b) => {
            let (a, b) = (eval(a, table, row, params)?.truth()?, eval(b, table, row, params)?.truth()?);
            Value::of_truth(match (a, b) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            })
        }
        Expr::Binary(op, a, b) => binary(*op, eval(a, table, row, params)?, eval(b, table, row, params)?)?,
    })
}

fn binary(op: Op, a: Value, b: Value) -> Result<Value, String> {
    if a == Value::Null || b == Value::Null {
        return Ok(Value::Null);
    }
    let overflow = || "an integer overflowed".to_string();
    Ok(match (op, &a, &b) {
        (Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge, Value::Int(_), Value::Int(_))
        | (Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge, Value::Text(_), Value::Text(_)) => {
            let order = a.sort_cmp(&b);
            Value::of_truth(Some(match op {
                Op::Eq => order.is_eq(),
                Op::Ne => order.is_ne(),
                Op::Lt => order.is_lt(),
                Op::Le => order.is_le(),
                Op::Gt => order.is_gt(),
                _ => order.is_ge(),
            }))
        }
        (Op::Add, Value::Int(x), Value::Int(y)) => Value::Int(x.checked_add(*y).ok_or_else(overflow)?),
        (Op::Sub, Value::Int(x), Value::Int(y)) => Value::Int(x.checked_sub(*y).ok_or_else(overflow)?),
        (Op::Mul, Value::Int(x), Value::Int(y)) => Value::Int(x.checked_mul(*y).ok_or_else(overflow)?),
        (Op::Div, Value::Int(_), Value::Int(0)) => return Err("division by zero".into()),
        (Op::Div, Value::Int(x), Value::Int(y)) => Value::Int(x.checked_div(*y).ok_or_else(overflow)?),
        (Op::Concat, Value::Text(x), Value::Text(y)) => Value::Text(format!("{x}{y}")),
        _ => return Err(format!("{op:?} can't take {} and {}", shown(&a), shown(&b))),
    })
}

fn keeps(filter: &Option<Expr>, table: &Table, row: Option<&[Value]>, params: &[Value]) -> Result<bool, String> {
    match filter {
        None => Ok(true),
        Some(expr) => Ok(eval(expr, table, row, params)?.truth()? == Some(true)),
    }
}

fn count(expr: &Option<Expr>, table: &Table, params: &[Value], what: &str) -> Result<Option<usize>, String> {
    let Some(expr) = expr else { return Ok(None) };
    match eval(expr, table, None, params)? {
        Value::Int(n) if n >= 0 => Ok(Some(usize::try_from(n).unwrap_or(usize::MAX))),
        other => Err(format!("{what} must be a whole number from 0, not {}", shown(&other))),
    }
}

/// Runs one statement that is not BEGIN, COMMIT or ROLLBACK (those belong
/// to the caller, who owns the copies).
pub fn run(tables: &mut Tables, statement: &Statement, params: &[Value]) -> Result<Output, String> {
    match statement {
        Statement::CreateTable { name, columns, if_not_exists } => {
            if tables.contains_key(name) {
                return if *if_not_exists { Ok(Output::default()) } else { Err(format!("table {name} is there already")) };
            }
            let mut seen = BTreeSet::new();
            for column in columns {
                if !seen.insert(&column.name) {
                    return Err(format!("column {} is named twice", column.name));
                }
            }
            if columns.iter().filter(|c| c.primary_key).count() > 1 {
                return Err("a table has one primary key column at most".into());
            }
            tables.insert(name.clone(), Table { columns: columns.clone(), rows: Vec::new() });
            Ok(Output::default())
        }
        Statement::DropTable { name, if_exists } => {
            if tables.remove(name).is_none() && !if_exists {
                return Err(format!("no table {name}"));
            }
            Ok(Output::default())
        }
        Statement::Insert { table: name, columns, rows } => {
            let table = tables.get(name).ok_or_else(|| format!("no table {name}"))?;
            let targets: Vec<usize> = match columns {
                Some(names) => names.iter().map(|n| table.column(n)).collect::<Result<_, _>>()?,
                None => (0..table.columns.len()).collect(),
            };
            if targets.iter().collect::<BTreeSet<_>>().len() != targets.len() {
                return Err("a column is named twice".into());
            }
            if table.rows.len() + rows.len() > MAX_ROWS {
                return Err(format!("a table holds {MAX_ROWS} rows at most"));
            }
            let mut copy = table.clone();
            let empty = vec![Value::Null; copy.columns.len()];
            for exprs in rows {
                if exprs.len() != targets.len() {
                    return Err(format!("{} values for {} columns", exprs.len(), targets.len()));
                }
                let mut row = empty.clone();
                for (expr, &target) in exprs.iter().zip(&targets) {
                    row[target] = eval(expr, table, None, params)?;
                }
                copy.rows.push(row);
            }
            copy.check()?;
            tables.insert(name.clone(), copy);
            Ok(Output { changed: rows.len(), ..Output::default() })
        }
        Statement::Update { table: name, set, filter } => {
            let table = tables.get(name).ok_or_else(|| format!("no table {name}"))?;
            let targets: Vec<(usize, &Expr)> = set.iter().map(|(n, e)| Ok((table.column(n)?, e))).collect::<Result<_, String>>()?;
            let mut copy = table.clone();
            let mut changed = 0;
            for (old, new) in table.rows.iter().zip(copy.rows.iter_mut()) {
                if keeps(filter, table, Some(old), params)? {
                    for (target, expr) in &targets {
                        new[*target] = eval(expr, table, Some(old), params)?;
                    }
                    changed += 1;
                }
            }
            copy.check()?;
            tables.insert(name.clone(), copy);
            Ok(Output { changed, ..Output::default() })
        }
        Statement::Delete { table: name, filter } => {
            let table = tables.get(name).ok_or_else(|| format!("no table {name}"))?;
            let mut kept = Vec::new();
            for row in &table.rows {
                if !keeps(filter, table, Some(row), params)? {
                    kept.push(row.clone());
                }
            }
            let changed = table.rows.len() - kept.len();
            if let Some(table) = tables.get_mut(name) {
                table.rows = kept;
            }
            Ok(Output { changed, ..Output::default() })
        }
        Statement::Select { table: name, picks, filter, order, limit, offset } => {
            let table = tables.get(name).ok_or_else(|| format!("no table {name}"))?;
            let mut rows: Vec<&Vec<Value>> = Vec::new();
            for row in &table.rows {
                if keeps(filter, table, Some(row), params)? {
                    rows.push(row);
                }
            }
            let counting = picks.iter().any(|p| *p == Pick::Count);
            if counting && picks.iter().any(|p| *p != Pick::Count) {
                return Err("count(*) can't be picked with anything else".into());
            }
            if !order.is_empty() {
                let mut keyed = Vec::with_capacity(rows.len());
                for row in rows {
                    let key: Vec<Value> = order.iter().map(|(e, _)| eval(e, table, Some(row), params)).collect::<Result<_, _>>()?;
                    keyed.push((key, row));
                }
                keyed.sort_by(|(a, _), (b, _)| {
                    for ((x, y), (_, descending)) in a.iter().zip(b).zip(order) {
                        let o = x.sort_cmp(y);
                        if o.is_ne() {
                            return if *descending { o.reverse() } else { o };
                        }
                    }
                    std::cmp::Ordering::Equal
                });
                rows = keyed.into_iter().map(|(_, row)| row).collect();
            }
            let skip = count(offset, table, params, "OFFSET")?.unwrap_or(0);
            let take = count(limit, table, params, "LIMIT")?.unwrap_or(usize::MAX);
            if counting {
                let n = rows.len().saturating_sub(skip).min(take);
                return Ok(Output { columns: vec!["count".into(); picks.len()], rows: vec![vec![Value::Int(n as i64); picks.len()]], changed: 0 });
            }
            let mut columns = Vec::new();
            for pick in picks {
                match pick {
                    Pick::All => columns.extend(table.columns.iter().map(|c| c.name.clone())),
                    Pick::Expr(_, label) => columns.push(label.clone()),
                    Pick::Count => {}
                }
            }
            let mut out = Vec::new();
            for row in rows.into_iter().skip(skip).take(take) {
                let mut values = Vec::with_capacity(columns.len());
                for pick in picks {
                    match pick {
                        Pick::All => values.extend(row.iter().cloned()),
                        Pick::Expr(expr, _) => values.push(eval(expr, table, Some(row), params)?),
                        Pick::Count => {}
                    }
                }
                out.push(values);
            }
            Ok(Output { columns, rows: out, changed: 0 })
        }
        Statement::Begin | Statement::Commit | Statement::Rollback => Err("BEGIN, COMMIT and ROLLBACK are run by the database".into()),
    }
}

/// Whether a statement can change the tables.
pub fn writes(statement: &Statement) -> bool {
    !matches!(statement, Statement::Select { .. } | Statement::Begin | Statement::Commit | Statement::Rollback)
}
