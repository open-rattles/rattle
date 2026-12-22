# client

An HTTP/1.1 client for the Rattle back end, on `std::net`: it connects, writes one request and reads the answer. Every decision lives in pure modules with no I/O (`url`, `request`, `response`), so they can be proved; what remains in `lib.rs` is a small amount of trusted I/O. Tracking: [#280](https://github.com/openrattleorg/rattle/issues/280).

**There is no TLS yet ([#271](https://github.com/openrattleorg/rattle/issues/271)).** Only `http://` URLs work, so use it for services on a private network, never across the internet. An `https://` URL is refused, not downgraded.

```rust
use client::{request::Request, send, Options};

let request = Request::new("POST", "http://10.0.0.5:8080/notes")?
    .header("Content-Type", "application/json")?
    .body(br#"{"text":"hi"}"#);
let answer = send(&request, &Options::default())?;
println!("{} {}", answer.status, String::from_utf8_lossy(&answer.body));
```

| Part | What it does |
|---|---|
| `Url::parse` | `http://` only. A host name, an IPv4 address or `[IPv6]`, and a port (default 80). `user@host` is refused, the fragment is dropped, an empty path becomes `/` |
| `Request` | `new(method, url)` takes `GET`, `HEAD`, `POST` or any other token. `header` and `body` add your own fields and body. `Host`, `Content-Length`, `Transfer-Encoding`, `Connection` and `Proxy-Authorization` are written by the client and refused if you set them; a method, name or value that could split the request is refused when you give it |
| `send` | One request for each connection, always `Connection: close`. Skips up to 8 `1xx` answers and returns the final one. A 4xx or 5xx is an answer, not an error, also when it comes before the server has read the whole body |
| `send_via` / `open_via` | Like `send` and `open`, but through a forward proxy (`proxy::Proxy`): connects to the proxy and writes the target in absolute-form (RFC 9112 section 3.2.2), with the `Host` of the target. `Proxy-Authorization` goes to the proxy only, when the proxy has one |
| `proxy::Proxy` | A forward proxy for `http://` URLs: `Proxy::new("host:port")` (the address may carry an `http://` prefix, the form `http_proxy` commonly holds; or `Proxy::with_authorization` for a `Proxy-Authorization` value, refused when it holds a control byte other than TAB or DEL; the fields are private, read through `host()`, `port()` and `authorization()`). `proxy::from_env(url)` reads `http_proxy` and `no_proxy` only when asked, matching the names exactly; `HTTP_PROXY` (uppercase) is ignored, because a CGI script could set it from a request header. An `http_proxy` address that does not parse means no proxy applies; a plain `no_proxy` entry names the host exactly, and a leading dot (`.example.com`) names that domain and its subdomains |
| `open` | Like `send`, but gives the head once it is read and a `Body` to read as it arrives (a stream of events). Connecting, writing and the head share the timeout; then each read waits at most the timeout, so a stream lasts while data keeps coming. A body with a length ends there, and a close before it is an `UnexpectedEof` error; a chunked answer is refused |
| `pool::Pool` | A pool of idle connections. `send` takes `&self`, so any number of threads can share one pool; it takes an idle connection to the host when it has one and puts it back when the answer was read whole, is HTTP/1.1 (an HTTP/1.0 answer is never kept), neither side said `close`, no byte came after the end of the answer, and the body did not end at the connection close (RFC 9112 section 9.3); a write that failed, or a request that carried a body with an error answer, is not pooled, because the server may not have read the whole request. An idle connection is peeked before reuse without blocking: any byte waiting or an end of file means it is dropped and a fresh one is taken. Limits: `per_host` idle connections to one host (compared case-insensitively, an IPv6 address in any text form; a host at its limit gives up its longest-idle connection and keeps the new one), `total` in all (when full, the connection that has been idle longest is dropped and the new one is kept), and an `idle` time after which an idle connection is dropped, counted from when it was returned and measured against a clock that is passed in. A request that fails because a reused connection died before any byte of the answer is retried once on a fresh connection, only for an idempotent method (RFC 9110 section 9.2.2) |
| `websocket::connect` | Opens a WebSocket to a `ws://` (or `http://`) URL; `wss://` is refused. The handshake shares the timeout; an answer that is not the server's `101` for our own key is `Malformed`. Gives a `ws::blocking::Socket` and the subprotocol chosen. The key and each frame's mask come from a `RandomState` keyed by the system, new for each connection. Messages are limited to `max_body` |
| `Error` | `BadUrl`, `BadRequest`, `Connect` (no host or no connection), `Timeout`, `Io` (the connection failed later), `Malformed` (not an answer, or cut short) and `TooLarge` |

The body ends where RFC 9112 section 6.3 says: none for HEAD, 204 and 304; chunked (decoded by `http::chunked`, the decoder the server uses: sizes checked for overflow, extensions ignored, trailers read and dropped, a bare LF refused); `Content-Length`; otherwise when the server closes. A `Content-Length` beside `Transfer-Encoding`, two different ones and any transfer coding but plain `chunked` are refused. A body that ends before its length is an error, never a short answer.

`Options` (every field can be changed): `timeout` 30 s for the whole exchange, so a server that sends a byte now and then cannot hold the caller; `max_head` 16 KiB (also the limit of a chunk size line and of the trailer section); `max_headers` 100 (also the most trailer fields); `max_body` 10 MiB. One limit is not an option: size lines may add up to at most 16 KiB beyond 16 bytes a chunk and two for each byte of data, so a body of one byte chunks in long lines is refused as too large (`http::chunked::MAX_EXCESS`). A refused body may have cost up to one read buffer (8 KiB) more than `max_body` from the socket.

Redirects are not followed: the 3xx answer is returned, because a client that follows blindly can be sent to a place (another host, an internal address) the caller never named.

```rust
use client::pool::{Limits, Pool};
use client::{request::Request, Options};

let pool = Pool::new(Limits::default());
let request = Request::new("GET", "http://10.0.0.5:8080/notes")?;
let answer = pool.send(&request, &Options::default())?;
```

A forward proxy (RFC 9110 section 7.6) is given by the caller: `Proxy::new("host:port")` names the proxy, and `send_via` or `open_via` connect to it and write the target in absolute-form (`GET http://example.com/path HTTP/1.1`), with the `Host` of the target. `Proxy-Authorization` is sent to the proxy only, and only when the proxy was given one with `Proxy::with_authorization`; the field is refused as a direct header, so it is never sent to a target without a proxy. It crosses the network to the proxy in clear text, like everything this client sends. No environment variable is read unless the caller asks: `proxy::from_env(url)` reads `http_proxy` and `no_proxy`, matching the names exactly (the system lookup of a name ignores case on Windows), and ignores `HTTP_PROXY` (uppercase), which a CGI script could set from the `Proxy:` header of a request. `Pool` does not go through a proxy.

Not here yet: TLS (so no `wss://`), a request body that streams, `Expect: 100-continue`. Looking up a host name has no deadline (`std` cannot bound it); an address needs none.

```sh
stack/test.sh client
```
