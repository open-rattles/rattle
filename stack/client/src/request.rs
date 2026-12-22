//! Writing a request: request line, fields and body, as bytes.
//!
//! Owns: `Request`, `to_bytes` and `write_to`.
//! Never absorbs: writing to the socket, which is `lib.rs`.
//! The properties it keeps, tested in `tests.rs` and `tests/proxy.rs`:
//! nothing the caller gives can split or add a request: a method or field
//! name that is not a token, or a field value with a control byte other
//! than TAB, or DEL (CR, LF, NUL, ...), is refused when it is given, and
//! `Host`, `Content-Length`, `Transfer-Encoding` and `Connection` are
//! written by this module and never taken from the caller, while
//! `Proxy-Authorization` comes only from a `Proxy`, whose constructor
//! refuses the same bytes; `Content-Length` is the body's real length; every
//! request written by `write_to` says `Connection: close`, while
//! `to_bytes_keep_alive` leaves the connection open (HTTP/1.1 defaults to
//! persistent, RFC 9112 section 9.3). Through a
//! proxy, the target is written in absolute-form (RFC 9112 section 3.2.2)
//! and `Proxy-Authorization` is added when the proxy has one; without a
//! proxy, no `Proxy-Authorization` is ever written.

use crate::proxy::Proxy;
use crate::url::Url;
use crate::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    method: String,
    url: Url,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    /// Any token is a method, except `CONNECT`, whose target is not a path.
    pub fn new(method: &str, url: &str) -> Result<Request, Error> {
        if !is_token(method) || method == "CONNECT" {
            return Err(Error::BadRequest("the method is not a token, or is CONNECT"));
        }
        Ok(Request { method: method.to_string(), url: Url::parse(url)?, headers: Vec::new(), body: Vec::new() })
    }

    /// Adds a field, refusing one that would break the request.
    pub fn header(mut self, name: &str, value: &str) -> Result<Request, Error> {
        let ours = ["host", "content-length", "transfer-encoding", "connection"];
        if !is_token(name) || ours.iter().any(|n| name.eq_ignore_ascii_case(n)) || name.eq_ignore_ascii_case("proxy-authorization") {
            return Err(Error::BadRequest("a field name that is not a token, or one this client writes itself"));
        }
        if value.bytes().any(|b| (b < b' ' && b != b'\t') || b == 0x7f) {
            return Err(Error::BadRequest("a field value with a control byte other than TAB, or DEL"));
        }
        self.headers.push((name.to_string(), value.to_string()));
        Ok(self)
    }

    pub fn body(mut self, body: &[u8]) -> Request {
        self.body = body.to_vec();
        self
    }

    pub fn method(&self) -> &str {
        &self.method
    }

    /// Whether the request carries a body.
    pub fn has_body(&self) -> bool {
        !self.body.is_empty()
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.write_to(None)
    }

    /// Writes the request as bytes. Through `proxy`, the target is given in
    /// absolute-form (RFC 9112 section 3.2.2) and `Proxy-Authorization` is
    /// added when the proxy has one; without a proxy, the target is the path
    /// and no `Proxy-Authorization` is ever written.
    pub fn write_to(&self, proxy: Option<&Proxy>) -> Vec<u8> {
        self.write(proxy, true)
    }

    /// The request bytes for a connection the pool keeps open: the same
    /// request, but without `Connection: close` (RFC 9112 section 9.3:
    /// HTTP/1.1 defaults to a persistent connection).
    pub fn to_bytes_keep_alive(&self) -> Vec<u8> {
        self.write(None, false)
    }

    fn write(&self, proxy: Option<&Proxy>, close: bool) -> Vec<u8> {
        let target = match proxy {
            Some(_) => format!("http://{}{}", self.url.authority(), self.url.target),
            None => self.url.target.clone(),
        };
        let mut out = format!("{} {} HTTP/1.1\r\nHost: {}\r\n", self.method, target, self.url.authority());
        for (name, value) in &self.headers {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some(proxy) = proxy {
            if let Some(authorization) = proxy.authorization() {
                out.push_str(&format!("Proxy-Authorization: {authorization}\r\n"));
            }
        }
        // RFC 9110 section 8.6: POST and PUT say so even when the body is empty.
        if !self.body.is_empty() || self.method == "POST" || self.method == "PUT" {
            out.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        if close {
            out.push_str("Connection: close\r\n");
        }
        out.push_str("\r\n");
        let mut bytes = out.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

/// RFC 9110 `token` characters, used by methods and field names.
fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}
