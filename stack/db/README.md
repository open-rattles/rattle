# db

An embedded SQL database in one file, written in Rattle with no C library. The whole database is held in memory and each commit writes the whole file, so it fits an app's own data, not a data warehouse. One process at a time opens a file. Tracking: [#281](https://github.com/openrattleorg/rattle/issues/281).

```rust
use db::store::Database;
use db::value::Value;

let mut db = Database::open(Path::new("shop.db"))?;
db.execute("CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT NOT NULL)", &[])?;
db.execute("INSERT INTO item VALUES (?, ?)", &[Value::Int(1), Value::Text("tea".into())])?;
let found = db.execute("SELECT name FROM item WHERE id = ?", &[Value::Int(1)])?;
```

| Part | What it does |
|---|---|
| `value` | `Value` (`Null`, `Int(i64)`, `Text`) and the two column types; strict, nothing is converted |
| `parse` | SQL text to one `Statement`: CREATE TABLE, DROP TABLE, INSERT, SELECT (WHERE, ORDER BY, LIMIT, OFFSET, `count(*)`), UPDATE, DELETE, BEGIN, COMMIT, ROLLBACK. Anything else, and anything after the statement, is an error. Depth and size are bounded |
| `engine` | Runs a statement on the tables in memory, all or nothing. NULL is unknown; overflow and division by zero are errors |
| `file` | The file's bytes: a header, the tables and an FNV-1a sum. A file cut short, damaged or crafted is refused whole |
| `store` | `Database`: opens a file, runs statements with `?` parameters (exactly as many as the statement has), commits by writing a new file, flushing it and renaming it over the old one |
| `db FILE SQL` | A command that runs one statement and prints the rows, split by tabs |

What it keeps, each tested in `src/tests.rs`:

- values from the program go in only as `?` parameters and are data however they read;
- a value that does not fit its column, a NULL in a NOT NULL column and a repeated primary key are refused;
- a failed statement changes nothing, and ROLLBACK forgets every change since BEGIN;
- what committed is in the file when `execute` returns; a failed commit leaves the old file and keeps the transaction open to try again.

The sum finds damage, not tampering: whoever can write the file can write a good sum, so every table is checked against its own columns as it is read.

Run its tests with `stack/test.sh db`.
