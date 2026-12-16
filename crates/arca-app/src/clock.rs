//! Local wall-clock time for maintenance-window evaluation.
//!
//! GPUI has no clock API and the policy must follow the user's local time, so
//! this is a narrow Windows call behind a safe function. The non-Windows
//! fallback is UTC, and the app does not ship on other platforms.

/// Minutes since local midnight.
#[allow(unsafe_code)] // One audited Win32 call; see the SAFETY note below.
pub(crate) fn minute_of_day() -> u16 {
    #[cfg(windows)]
    {
        // SAFETY: `GetLocalTime` writes one SYSTEMTIME to the pointer and has
        // no other preconditions. The struct matches the documented layout.
        let mut local = WinSystemTime::default();
        unsafe { GetLocalTime(&mut local) };
        local.hour * 60 + local.minute
    }
    #[cfg(not(windows))]
    {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        ((seconds / 60) % (24 * 60)) as u16
    }
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct WinSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[cfg(windows)]
#[allow(unsafe_code)] // Declaring the documented Win32 entry point.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(time: *mut WinSystemTime);
}
