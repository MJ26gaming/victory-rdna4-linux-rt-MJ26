use std::{cell::RefCell, thread::LocalKey};

pub(crate) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_REFRESH_NOALLOC").is_some_and(|v| v == "1"))
}

/// Lease scratch only for the duration of this operation. Nested work on
/// the same runner gets its own buffer if the outer operation still needs it.
pub(crate) fn with<T: 'static, R>(
    slot: &'static LocalKey<RefCell<Vec<T>>>,
    work: impl FnOnce(&mut Vec<T>) -> R,
) -> R {
    if enabled() {
        slot.with(|slot| {
            if let Ok(mut buffer) = slot.try_borrow_mut() {
                buffer.clear();
                work(&mut buffer)
            } else {
                work(&mut Vec::new())
            }
        })
    } else {
        work(&mut Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_scratch_clears_reuses_and_keeps_nested_work_separate() {
        thread_local! {
            static SLOT: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        }
        let capacity = with(&SLOT, |outer| {
            outer.push(7);
            with(&SLOT, |inner| {
                assert!(inner.is_empty());
                inner.push(11);
            });
            assert_eq!(outer, &[7]);
            outer.capacity()
        });
        with(&SLOT, |next| {
            assert!(next.is_empty());
            assert_eq!(next.capacity(), if enabled() { capacity } else { 0 });
        });
    }
}
