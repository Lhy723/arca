//! The Windows build Arca is running on.
//!
//! `GetVersionExW` reports 6.2 unless the executable carries an application
//! manifest that declares the supported versions, and Arca ships no such
//! manifest, so the version comes from ntdll's `RtlGetVersion`, which reads it
//! from the kernel and cannot be lied to about itself.

/// The oldest Windows build this release claims to work on.
///
/// Windows 11 24H2 is build 26100; anything older is a different release than
/// the one tested, so the app says so instead of pretending otherwise.
pub(crate) const MINIMUM_BUILD: u32 = 26100;

/// Whether this build is one the release claims to support.
///
/// An unreadable build is not evidence of an unsupported one, so it is allowed
/// and the diagnostics line says the build could not be read.
pub(crate) fn is_supported(version: Option<WindowsVersion>) -> bool {
    version.is_none_or(|version| version.build >= MINIMUM_BUILD)
}

/// Major, minor and build number of the running Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

/// One line for the diagnostics report; the architecture is passed in so this
/// stays a pure function that a test can call anywhere.
pub(crate) fn describe(version: Option<WindowsVersion>, arch: &str) -> String {
    match version {
        Some(version) => format!(
            "windows {}.{} (build {}) {arch}",
            version.major, version.minor, version.build
        ),
        None => format!("windows (build unreadable) {arch}"),
    }
}

#[cfg(windows)]
#[allow(unsafe_code)] // One audited Win32 call; see the SAFETY note inside.
pub(crate) fn current() -> Option<WindowsVersion> {
    use windows::Win32::Foundation::NTSTATUS;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows::core::s;
    use windows::core::w;

    /// The ntdll entry point that reports the real version. Its status is
    /// `>= 0` on success, which is all this needs from it.
    type RtlGetVersion = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> NTSTATUS;

    // SAFETY: ntdll is loaded in every Windows process and `RtlGetVersion` is
    // its documented export with exactly this signature; the struct passed in
    // is owned by this function and sized by its own `dwOSVersionInfoSize`.
    unsafe {
        let module = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let address = GetProcAddress(module, s!("RtlGetVersion"))?;
        let call: RtlGetVersion = std::mem::transmute(address);
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..OSVERSIONINFOW::default()
        };
        if call(&mut info).is_err() {
            return None;
        }
        Some(WindowsVersion {
            major: info.dwMajorVersion,
            minor: info.dwMinorVersion,
            build: info.dwBuildNumber,
        })
    }
}

#[cfg(not(windows))]
pub(crate) fn current() -> Option<WindowsVersion> {
    None
}

#[cfg(test)]
mod tests {
    use super::{MINIMUM_BUILD, WindowsVersion, describe, is_supported};

    #[test]
    fn a_known_build_is_reported_with_its_numbers() {
        let version = WindowsVersion {
            major: 10,
            minor: 0,
            build: 26300,
        };
        assert_eq!(
            describe(Some(version), "x86_64"),
            "windows 10.0 (build 26300) x86_64"
        );
    }

    #[test]
    fn an_unreadable_build_is_admitted_rather_than_invented() {
        assert_eq!(
            describe(None, "aarch64"),
            "windows (build unreadable) aarch64"
        );
    }

    #[test]
    fn the_floor_is_the_24h2_build() {
        assert_eq!(MINIMUM_BUILD, 26100);
        let older = WindowsVersion {
            major: 10,
            minor: 0,
            build: 22631,
        };
        let newer = WindowsVersion {
            major: 10,
            minor: 0,
            build: 26100,
        };
        assert!(!is_supported(Some(older)));
        assert!(is_supported(Some(newer)));
    }

    #[test]
    fn an_unreadable_build_is_not_treated_as_a_short_one() {
        assert!(is_supported(None));
    }

    #[test]
    fn the_running_build_is_read_on_windows() {
        if cfg!(windows) {
            let version = super::current().expect("RtlGetVersion answers on Windows");
            assert!(version.major >= 10, "unexpected major {}", version.major);
            assert!(version.build >= 10240, "unexpected build {}", version.build);
            eprintln!("running build: {}", describe(Some(version), "x86_64"));
        }
    }
}
