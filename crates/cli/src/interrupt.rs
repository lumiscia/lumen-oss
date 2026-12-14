use std::sync::{
    OnceLock,
    atomic::{AtomicI32, Ordering},
};

use lumen_engine::render::CancelToken;

pub(super) struct Interrupt {
    cancel: CancelToken,
    received: AtomicI32,
}

static INTERRUPT: OnceLock<Interrupt> = OnceLock::new();

impl Interrupt {
    /// Installs the handlers once, however often it's called.
    pub(super) fn install() -> CancelToken {
        INTERRUPT
            .get_or_init(|| {
                Self::register_handlers();
                Self {
                    cancel: CancelToken::new(),
                    received: AtomicI32::new(0),
                }
            })
            .cancel
            .clone()
    }

    /// An interrupt before the state is set takes the default action.
    fn register_handlers() {
        #[cfg(unix)]
        for signal in [libc::SIGINT, libc::SIGTERM] {
            let handler = Self::on_signal as extern "C" fn(libc::c_int);
            // SAFETY: the handler only touches atomics and calls async-signal-safe functions.
            unsafe { libc::signal(signal, handler as libc::sighandler_t) };
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
            // SAFETY: the callback and its state stay valid for the process.
            if unsafe { SetConsoleCtrlHandler(Some(Self::on_event), 1) } == 0 {
                eprintln!(
                    "could not install console handler: {}",
                    std::io::Error::last_os_error()
                );
            }
        }
    }

    /// The first interrupt requests cleanup. A second one ends the process at once.
    #[cfg(any(unix, windows))]
    fn request(signal: i32) -> bool {
        let Some(state) = INTERRUPT.get() else {
            return false;
        };
        if state.received.swap(signal, Ordering::SeqCst) != 0 {
            return false;
        }
        state.cancel.cancel();
        true
    }

    #[cfg(windows)]
    unsafe extern "system" fn on_event(event: u32) -> i32 {
        use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
        // Returning zero passes the event to the next console handler.
        i32::from(matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) && Self::request(1))
    }

    #[cfg(unix)]
    extern "C" fn on_signal(signal: libc::c_int) {
        if !Self::request(signal) {
            Self::raise_by_default(signal);
        }
    }

    #[cfg(unix)]
    fn raise_by_default(signal: libc::c_int) {
        // SAFETY: restore the default action, which ends the process, and send the signal.
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }

    pub(super) fn received() -> i32 {
        INTERRUPT
            .get()
            .map_or(0, |state| state.received.load(Ordering::SeqCst))
    }

    pub(super) fn end_like_the_signal() {
        let signal = Self::received();
        if signal != 0 {
            #[cfg(unix)]
            Self::raise_by_default(signal);
            #[cfg(windows)]
            std::process::exit(windows_sys::Win32::Foundation::STATUS_CONTROL_C_EXIT);
        }
    }
}
