//! Performance instrumentation via the [`tracing`] crate.
//!
//! Requires feature `"tracing"` to be active. When the feature is off, [`trace_span!`] and
//! [`trace_event!`] expand to no-ops (the span body still runs).
//!
//! The application chooses how to collect spans — for example by installing a
//! [`tracing-tracy`] `TracyLayer` for [Tracy](https://github.com/wolfpld/tracy), or any other
//! `tracing` subscriber.
//!
//! Lemna emits debug-level spans for key phases such as event handling, drawing, and rendering.
//!
//! [`tracing`]: https://docs.rs/tracing
//! [`tracing-tracy`]: https://docs.rs/tracing-tracy

/// Run `$body` inside a named debug span. Returns the body's value.
///
/// When feature `tracing` is off, expands to just `$body`.
///
/// ```ignore
/// trace_span!("UI::draw", {
///     // ...
/// });
/// ```
#[macro_export]
macro_rules! trace_span {
    ($name:literal, $body:expr) => {{
        // Bind `$body` once so rust-analyzer does not treat call-site tokens as
        // inactive under the unused `cfg` branch (which greys them out in the editor).
        let mut __lemna_trace_body = || $body;
        #[cfg(feature = "tracing")]
        {
            ::tracing::debug_span!(target: "lemna", $name).in_scope(__lemna_trace_body)
        }
        #[cfg(not(feature = "tracing"))]
        {
            __lemna_trace_body()
        }
    }};
}

/// Emit a point-in-time debug event. No-op when feature `tracing` is off.
#[macro_export]
macro_rules! trace_event {
    ($name:expr) => {
        #[cfg(feature = "tracing")]
        {
            ::tracing::debug!(target: "lemna", message = $name);
        }
    };
}
