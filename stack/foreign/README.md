# foreign

The calls into other languages that the stack needs and plain Rust cannot make. Each is one module with one
declaration, one `unsafe` block with its `SAFETY` comment, and a safe function around it; the crates that use it
stay free of `unsafe`. Tracking: [#850](https://github.com/openrattleorg/rattle/issues/850). It is the first crate
in `test.sh`, uses no other crate, and has no dependency.

| Module | What | Notes |
|---|---|---|
| `prng` (Windows only) | `process_prng(buf) -> bool` | `ProcessPrng` of `bcryptprimitives.dll`: one call fills the whole buffer; `true` unless the system says 0. An empty buffer is `true` with no call. Windows 8 or later, by the page |

On any other system the crate is empty.

`ProcessPrng` is declared with `#[link(name = "bcryptprimitives", kind = "raw-dylib")]`, so `rustc` writes the import
itself: no import library, no build script, no dependency. It is what Rust's own `std` takes its random keys from.
[`crypto::random`](../crypto/README.md#random-bytes) is its only user, and decides what a failure means (an error and a
zeroed buffer): this crate has no logic of its own to get wrong.

## Tests

`stack\test.ps1 foreign` on Windows: an empty buffer, nine sizes up to 70,000 bytes (every 4 KiB must hold a nonzero
byte, and the end must be written), two fills that differ, and a fill of 33 MiB in one call with about half of its bits
set. That last check finds a broken source (zeros, a pattern), nothing finer. On Unix the crate has no code, so its test
binary has no tests. Nothing here is proved.
