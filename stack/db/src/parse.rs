// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! SQL text to a `Statement`. Pure.
//!
//! The statements: CREATE TABLE, DROP TABLE, INSERT, SELECT (WHERE, ORDER
//! BY, LIMIT and OFFSET, `count(*)`), UPDATE, DELETE, BEGIN, COMMIT and
//! ROLLBACK, one per call, an ending `;` allowed. Keywords and names are
//! case-insensitive; a name is kept in lowercase. Values from the program
//! go in as `?` parameters, never into the text.

use crate::value::{Type, Value};

/// The most tokens one statement may have.
pub const MAX_TOKENS: usize = 100_000;

/// How deep an expression may nest.
pub const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Int(i64),
    Text(String),
    Param,
    Symbol(&'static str),
}

const SYMBOLS: [&str; 16] = ["<=", ">=", "!=", "<>", "||", "(", ")", ",", ";", "*", "=", "<", ">", "+", "-", "/"];

fn lex(sql: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if out.len() >= MAX_TOKENS {
            return Err(format!("more than {MAX_TOKENS} tokens"));
        }
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '-' && chars.get(i + 1) == Some(&'-') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Token::Word(chars[start..i].iter().collect::<String>().to_ascii_lowercase()));
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Token::Int(text.parse().map_err(|_| format!("{text} is too large for an integer"))?));
        } else if c == '\'' {
            let mut text = String::new();
            i += 1;
            loop {
                match chars.get(i) {
                    None => return Err("a string is not closed".into()),
                    Some('\'') if chars.get(i + 1) == Some(&'\'') => {
                        text.push('\'');
                        i += 2;
                    }
                    Some('\'') => {
                        i += 1;
                        break;
                    }
                    Some(&other) => {
                        text.push(other);
                        i += 1;
                    }
                }
            }
            out.push(Token::Text(text));
        } else if c == '?' {
            out.push(Token::Param);
            i += 1;
        } else {
            let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
            let symbol = SYMBOLS.iter().find(|s| rest.starts_with(*s)).ok_or_else(|| format!("unexpected {c:?}"))?;
            out.push(Token::Symbol(symbol));
            i += symbol.chars().count();
        }
    }
    Ok(out)
}

/// A binary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Concat,
}

/// An expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Value(Value),
    /// The `?` with this index, from 0.
    Param(usize),
    Column(String),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    /// `IS NULL`, or `IS NOT NULL` when the flag is set.
    IsNull(Box<Expr>, bool),
    Binary(Op, Box<Expr>, Box<Expr>),
}

/// A column in CREATE TABLE.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDef {
    pub name: String,
    pub ty: Type,
    pub primary_key: bool,
    pub not_null: bool,
}

/// One thing a SELECT returns.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    All,
    Count,
    Expr(Expr, String),
}

/// One statement.
#[derive(Clone, Debug, PartialEq)]
pub enum Statement {
    CreateTable { name: String, columns: Vec<ColumnDef>, if_not_exists: bool },
    DropTable { name: String, if_exists: bool },
    Insert { table: String, columns: Option<Vec<String>>, rows: Vec<Vec<Expr>> },
    Select { table: String, picks: Vec<Pick>, filter: Option<Expr>, order: Vec<(Expr, bool)>, limit: Option<Expr>, offset: Option<Expr> },
    Update { table: String, set: Vec<(String, Expr)>, filter: Option<Expr> },
    Delete { table: String, filter: Option<Expr> },
    Begin,
    Commit,
    Rollback,
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    params: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Token::Word(w)) if w == word)
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        if found {
            self.at += 1;
        }
        found
    }

    fn word(&mut self, word: &str) -> Result<(), String> {
        if self.eat_word(word) { Ok(()) } else { Err(format!("expected {}", word.to_ascii_uppercase())) }
    }

    fn eat(&mut self, symbol: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Symbol(s)) if *s == symbol);
        if found {
            self.at += 1;
        }
        found
    }

    fn symbol(&mut self, symbol: &str) -> Result<(), String> {
        if self.eat(symbol) { Ok(()) } else { Err(format!("expected {symbol}")) }
    }

    fn name(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Token::Word(w)) if !KEYWORDS.contains(&w.as_str()) => Ok(w),
            _ => Err("expected a name".into()),
        }
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Result<T, String>) -> Result<Vec<T>, String> {
        let mut out = vec![item(self)?];
        while self.eat(",") {
            out.push(item(self)?);
        }
        Ok(out)
    }

    fn expr(&mut self) -> Result<Expr, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("an expression nests deeper than {MAX_DEPTH}"));
        }
        let out = self.or();
        self.depth -= 1;
        out
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut left = self.and()?;
        while self.eat_word("or") {
            left = Expr::Binary(Op::Or, Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut left = self.not()?;
        while self.eat_word("and") {
            left = Expr::Binary(Op::And, Box::new(left), Box::new(self.not()?));
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, String> {
        if self.eat_word("not") {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return Err(format!("an expression nests deeper than {MAX_DEPTH}"));
            }
            let inner = self.not();
            self.depth -= 1;
            return Ok(Expr::Not(Box::new(inner?)));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        let left = self.additive()?;
        if self.eat_word("is") {
            let negated = self.eat_word("not");
            self.word("null")?;
            return Ok(Expr::IsNull(Box::new(left), negated));
        }
        let op = match self.peek() {
            Some(Token::Symbol("=")) => Op::Eq,
            Some(Token::Symbol("!=" | "<>")) => Op::Ne,
            Some(Token::Symbol("<")) => Op::Lt,
            Some(Token::Symbol("<=")) => Op::Le,
            Some(Token::Symbol(">")) => Op::Gt,
            Some(Token::Symbol(">=")) => Op::Ge,
            _ => return Ok(left),
        };
        self.at += 1;
        Ok(Expr::Binary(op, Box::new(left), Box::new(self.additive()?)))
    }

    fn additive(&mut self) -> Result<Expr, String> {
        let mut left = self.multiplicative()?;
        loop {
            let op = match self.peek() {
                Some(Token::Symbol("+")) => Op::Add,
                Some(Token::Symbol("-")) => Op::Sub,
                Some(Token::Symbol("||")) => Op::Concat,
                _ => return Ok(left),
            };
            self.at += 1;
            left = Expr::Binary(op, Box::new(left), Box::new(self.multiplicative()?));
        }
    }

    fn multiplicative(&mut self) -> Result<Expr, String> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Symbol("*")) => Op::Mul,
                Some(Token::Symbol("/")) => Op::Div,
                _ => return Ok(left),
            };
            self.at += 1;
            left = Expr::Binary(op, Box::new(left), Box::new(self.unary()?));
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return Err(format!("an expression nests deeper than {MAX_DEPTH}"));
            }
            let inner = self.unary();
            self.depth -= 1;
            return Ok(Expr::Neg(Box::new(inner?)));
        }
        match self.next() {
            Some(Token::Int(n)) => Ok(Expr::Value(Value::Int(n))),
            Some(Token::Text(t)) => Ok(Expr::Value(Value::Text(t))),
            Some(Token::Param) => {
                self.params += 1;
                Ok(Expr::Param(self.params - 1))
            }
            Some(Token::Word(w)) if w == "null" => Ok(Expr::Value(Value::Null)),
            Some(Token::Word(w)) if !KEYWORDS.contains(&w.as_str()) => Ok(Expr::Column(w)),
            Some(Token::Symbol("(")) => {
                let inner = self.expr()?;
                self.symbol(")")?;
                Ok(inner)
            }
            _ => Err("expected a value".into()),
        }
    }

    fn statement(&mut self) -> Result<Statement, String> {
        let Some(Token::Word(first)) = self.next() else { return Err("expected a statement".into()) };
        match first.as_str() {
            "create" => {
                self.word("table")?;
                let if_not_exists = self.eat_word("if");
                if if_not_exists {
                    self.word("not")?;
                    self.word("exists")?;
                }
                let name = self.name()?;
                self.symbol("(")?;
                let columns = self.list(|p| {
                    let name = p.name()?;
                    let ty = if p.eat_word("integer") || p.eat_word("int") {
                        Type::Integer
                    } else if p.eat_word("text") {
                        Type::Text
                    } else {
                        return Err(format!("column {name}: the type must be INTEGER or TEXT"));
                    };
                    let (mut primary_key, mut not_null) = (false, false);
                    loop {
                        if p.eat_word("primary") {
                            p.word("key")?;
                            primary_key = true;
                        } else if p.eat_word("not") {
                            p.word("null")?;
                            not_null = true;
                        } else {
                            break;
                        }
                    }
                    Ok(ColumnDef { name, ty, primary_key, not_null: not_null || primary_key })
                })?;
                self.symbol(")")?;
                Ok(Statement::CreateTable { name, columns, if_not_exists })
            }
            "drop" => {
                self.word("table")?;
                let if_exists = self.eat_word("if");
                if if_exists {
                    self.word("exists")?;
                }
                Ok(Statement::DropTable { name: self.name()?, if_exists })
            }
            "insert" => {
                self.word("into")?;
                let table = self.name()?;
                let columns = if self.eat("(") {
                    let names = self.list(Parser::name)?;
                    self.symbol(")")?;
                    Some(names)
                } else {
                    None
                };
                self.word("values")?;
                let rows = self.list(|p| {
                    p.symbol("(")?;
                    let row = p.list(Parser::expr)?;
                    p.symbol(")")?;
                    Ok(row)
                })?;
                Ok(Statement::Insert { table, columns, rows })
            }
            "select" => {
                let mut index = 0;
                let picks = self.list(|p| {
                    index += 1;
                    if p.eat("*") {
                        return Ok(Pick::All);
                    }
                    if p.is_word("count") && p.tokens.get(p.at + 1) == Some(&Token::Symbol("(")) {
                        p.at += 2;
                        p.symbol("*")?;
                        p.symbol(")")?;
                        return Ok(Pick::Count);
                    }
                    let expr = p.expr()?;
                    let label = if p.eat_word("as") {
                        p.name()?
                    } else if let Expr::Column(name) = &expr {
                        name.clone()
                    } else {
                        format!("column{index}")
                    };
                    Ok(Pick::Expr(expr, label))
                })?;
                self.word("from")?;
                let table = self.name()?;
                let filter = if self.eat_word("where") { Some(self.expr()?) } else { None };
                let mut order = Vec::new();
                if self.eat_word("order") {
                    self.word("by")?;
                    order = self.list(|p| {
                        let expr = p.expr()?;
                        let descending = if p.eat_word("desc") {
                            true
                        } else {
                            p.eat_word("asc");
                            false
                        };
                        Ok((expr, descending))
                    })?;
                }
                let (mut limit, mut offset) = (None, None);
                if self.eat_word("limit") {
                    limit = Some(self.expr()?);
                    if self.eat_word("offset") {
                        offset = Some(self.expr()?);
                    }
                }
                Ok(Statement::Select { table, picks, filter, order, limit, offset })
            }
            "update" => {
                let table = self.name()?;
                self.word("set")?;
                let set = self.list(|p| {
                    let column = p.name()?;
                    p.symbol("=")?;
                    Ok((column, p.expr()?))
                })?;
                let filter = if self.eat_word("where") { Some(self.expr()?) } else { None };
                Ok(Statement::Update { table, set, filter })
            }
            "delete" => {
                self.word("from")?;
                let table = self.name()?;
                let filter = if self.eat_word("where") { Some(self.expr()?) } else { None };
                Ok(Statement::Delete { table, filter })
            }
            "begin" => Ok(Statement::Begin),
            "commit" => Ok(Statement::Commit),
            "rollback" => Ok(Statement::Rollback),
            other => Err(format!("unknown statement {}", other.to_ascii_uppercase())),
        }
    }
}

/// Words that can't be names.
const KEYWORDS: [&str; 30] = [
    "and", "as", "asc", "begin", "by", "commit", "create", "delete", "desc", "drop", "exists", "from", "if", "insert", "into",
    "is", "key", "limit", "not", "null", "offset", "or", "order", "primary", "rollback", "select", "set", "table", "update",
    "values",
];

/// One statement and how many `?` it has.
pub fn parse(sql: &str) -> Result<(Statement, usize), String> {
    let mut parser = Parser { tokens: lex(sql)?, at: 0, params: 0, depth: 0 };
    let statement = parser.statement()?;
    parser.eat(";");
    if parser.at < parser.tokens.len() {
        return Err("more after the end of the statement".into());
    }
    Ok((statement, parser.params))
}
