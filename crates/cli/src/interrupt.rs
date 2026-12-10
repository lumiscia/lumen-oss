use lumen_engine::render::CancelToken;

/// A token the first SIGINT or SIGTERM cancels, so the render stops before its next frame and
/// removes its temporary file. A second signal ends the process at once.
pub(super) fn cancel_on_signals() -> CancelToken {
    let cancel = CancelToken::new();
    signals::install(&cancel);
    cancel
}

/// Ends the process by the signal that cancelled the render, as the signal would have without
/// [`cancel_on_signals`]. Returns when no signal came.
pub(super) fn end_like_the_signal() {
    signals::raise_received();
}

#[cfg(not(unix))]
mod signals {
    use lumen_engine::render::CancelToken;

    pub(super) fn install(_cancel: &CancelToken) {}

    pub(super) fn raise_received() {}
}

#[cfg(unix)]
mod signals {
    use std::sync::{
        OnceLock,
        atomic::{AtomicI32, Ordering},
    };

    use lumen_engine::render::CancelToken;

    static CANCEL: OnceLock<CancelToken> = OnceLock::new();
    /// The first signal received, or 0.
    static RECEIVED: AtomicI32 = AtomicI32::new(0);

    extern "C" fn on_signal(signal: libc::c_int) {
        if RECEIVED.swap(signal, Ordering::SeqCst) != 0 {
            raise_by_default(signal);
        }
        if let Some(cancel) = CANCEL.get() {
            cancel.cancel();
        }
    }

    pub(super) fn install(cancel: &CancelToken) {
        if CANCEL.set(cancel.clone()).is_err() {
            return;
        }
        let handler = on_signal as extern "C" fn(libc::c_int);
        for signal in [libc::SIGINT, libc::SIGTERM] {
            // SAFETY: the handler only touches atomics and calls `signal` and `raise`, which are
            // async-signal-safe.
            unsafe { libc::signal(signal, handler as libc::sighandler_t) };
        }
    }

    pub(super) fn raise_received() {
        match RECEIVED.load(Ordering::SeqCst) {
            0 => {}
            signal => raise_by_default(signal),
        }
    }

    fn raise_by_default(signal: libc::c_int) {
        // SAFETY: restores the default action, which ends the process, and sends the signal.
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
}
