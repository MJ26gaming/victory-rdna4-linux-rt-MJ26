//! Whether we run under Wine, for switches whose default is on there only.

/// Whether we run under Wine (its ntdll exports `wine_get_version`); the
/// same probe as `victory-hle`'s `xmem::on_wine`.
pub(crate) fn on_wine() -> bool {
    use std::sync::LazyLock;
    static WINE: LazyLock<bool> = LazyLock::new(|| {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        // SAFETY: plain lookups in ntdll, always loaded.
        unsafe {
            let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
            !ntdll.is_null() && GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()).is_some()
        }
    });
    *WINE
}
