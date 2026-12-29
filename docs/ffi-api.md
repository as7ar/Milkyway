# Native FFI contract

The native library exposes a small C ABI. Kotlin callers should use the generated FassionFruit bindings rather than declaring JNI or native signatures manually.

## Functions

| Function | Return | Meaning |
|---|---:|---|
| `milkyway_start_with_config(bind_address, identity_path, allow_unauthenticated)` | `0` | Runtime started and listener bound. |
| | `1` | A runtime is already running. |
| | `2` | A required string is null/invalid UTF-8 or the bind address is invalid. |
| | `3` | Runtime creation, binding, or startup readiness failed. |
| `milkyway_stop()` | `0` | Runtime stopped successfully. |
| | `1` | No runtime was running. |
| | `2` | Runtime shutdown failed or its thread panicked. |
| `milkyway_is_running()` | `0` / `1` | Whether the runtime thread is active. |
| `milkyway_bound_port()` | `0..=65535` | Bound signaling port; zero when no runtime is registered. |

## Input and ownership rules

- String arguments must point to valid, NUL-terminated UTF-8 strings for the duration of the call.
- The caller retains ownership of all input strings. The library copies them before returning.
- `allow_unauthenticated` is a testing-only transport option. Production deployments must leave it disabled; Bedrock login authentication remains fail-closed.
- The server identity key is persisted at `identity_path`. Protect this file as a secret and keep it stable across restarts.
- Start waits for listener readiness. Stop signals graceful shutdown and joins the runtime thread.
- FFI functions return status codes; Rust panics and internal error values are not allowed to unwind across the C ABI boundary.

## Error conventions

- Rust crates expose a crate-local `Result<T>` and typed `thiserror` error enums. Lower layers preserve their source errors through `#[from]` or transparent variants.
- The FFI boundary converts internal failures into the documented stable integer status codes.
- The Kotlin API converts non-zero status codes into `IllegalStateException` with the operation and status code.
- Status code meanings are part of the C ABI and must not be changed without updating this document and the Kotlin wrapper.
