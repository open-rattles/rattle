//! `cloud-db`: clients for cloud document and key-value databases.
//! See issue #1429.
//!
//! Currently implements Amazon DynamoDB (`GetItem`, `PutItem`, `DeleteItem`,
//! `Query`, and conditional writes via `Condition`), reusing `object_store`
//! for AWS Signature Version 4 signing (`service = "dynamodb"`), `json` for
//! RFC 8259 encoding/decoding, and `client` for HTTP. Firestore and Cosmos DB
//! are not implemented yet.
//!
//! Plain `http://` only: `client` has no way yet to pass caller-supplied TLS
//! roots. Use against a local endpoint or private network, never the public
//! internet.
//!
//! Secrets never appear in `Debug` output or in any error. The signing date
//! is given by the caller, never read from the clock.
//!
//! Like `object-store`, these files are Rattle's Rust dialect (`.rs`), so
//! rustc builds them today; contracts come when a file is renamed to `.rt`.

pub mod dynamodb;
pub mod error;

pub use dynamodb::{
    Attr, Condition, Config, DynamoDb, Item, QueryRequest, QueryResponse, MAX_BODY, MAX_ERROR_BODY,
    MAX_TABLE,
};
pub use error::{Error, ServerError};
pub use object_store::{Credentials, Date};

#[cfg(test)]
mod tests;
