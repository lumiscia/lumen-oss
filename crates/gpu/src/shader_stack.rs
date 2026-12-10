//! Compiling a user's shader on a stack sized for the longest source the engine accepts.
//!
//! A temporary workaround for an upstream naga limitation. Remove this module, its stack size and
//! its call sites once naga no longer needs it. Upstream issue: (to be linked).

/// The stack a user's shader compiles on: enough for a `wgsl_shader` source of up to 256 KiB, the
/// engine's limit, in a debug build, with room to spare.
#[cfg(not(target_arch = "wasm32"))]
pub const SHADER_COMPILE_STACK_BYTES: usize = 32 << 20;

/// Runs `compile`, which parses or builds a user's shader, on a thread with a stack of
/// [`SHADER_COMPILE_STACK_BYTES`], and waits for it. Fails only if the thread can't start.
#[cfg(not(target_arch = "wasm32"))]
pub fn on_shader_compile_stack<T: Send>(compile: impl FnOnce() -> T + Send) -> std::io::Result<T> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("lumen-shader-compile".into())
            .stack_size(SHADER_COMPILE_STACK_BYTES)
            .spawn_scoped(scope, compile)?;
        Ok(thread
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

/// Runs `compile` here: the browser compiles the shader's text itself.
#[cfg(target_arch = "wasm32")]
pub fn on_shader_compile_stack<T>(compile: impl FnOnce() -> T) -> std::io::Result<T> {
    Ok(compile())
}
