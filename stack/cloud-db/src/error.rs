//! Errors returned by cloud document-database clients.

use std::fmt;

/// Error returned by the database service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerError {
    /// HTTP status code (e.g. 400, 404, 500).
    pub status: u16,
    /// Service error code with any DynamoDB version prefix stripped
    /// (e.g. `ConditionalCheckFailedException`, `ResourceNotFoundException`).
    pub code: String,
    /// Human-readable message from the service, when present.
    pub message: String,
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.code.is_empty() {
            write!(f, "server returned status {}", self.status)
        } else {
            write!(f, "server returned {} ({})", self.status, self.code)
        }
    }
}

/// Errors produced locally or returned by the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The table name is empty, too long, or holds a disallowed character.
    BadTable(&'static str),
    /// A key, attribute name, or condition expression is invalid.
    BadKey(&'static str),
    /// A header value could not be built.
    BadHeader(&'static str),
    /// The caller-supplied signing date is invalid.
    BadDate(&'static str),
    /// The request or response exceeds a configured size limit.
    TooLarge(&'static str),
    /// A conditional write (`PutItem` / `DeleteItem`) was refused because the
    /// item changed or failed its condition (`ConditionalCheckFailedException`).
    ConditionFailed(ServerError),
    /// The server returned another non-2xx response.
    Server(ServerError),
    /// The server returned a 2xx body that could not be parsed as expected JSON.
    BadResponse(&'static str),
    /// The HTTP client failed to send the request or read the answer.
    Client(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadTable(w) => write!(f, "bad table name: {w}"),
            Error::BadKey(w) => write!(f, "bad key or expression: {w}"),
            Error::BadHeader(w) => write!(f, "bad header: {w}"),
            Error::BadDate(w) => write!(f, "bad date: {w}"),
            Error::TooLarge(w) => write!(f, "too large: {w}"),
            Error::ConditionFailed(e) => write!(f, "condition failed: {e}"),
            Error::Server(e) => e.fmt(f),
            Error::BadResponse(w) => write!(f, "bad response: {w}"),
            Error::Client(w) => write!(f, "client error: {w}"),
        }
    }
}

impl std::error::Error for Error {}
