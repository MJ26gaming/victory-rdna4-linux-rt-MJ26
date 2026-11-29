//! The title's buffer copies, done on the card at their place in the list
//! (`VICTORY_COPIES_IN_PLACE`, on by default; `0`: all at submission, on the
//! CPU, as before).
//!
//! A buffer copy was done in title memory when its list was submitted, before
//! any draw of the submission ran, and the host copies refreshed after it.
//! That is another order than the list's: draws ahead of the copy read what
//! it put; of two copies to the same bytes with a draw behind each, both
//! draws read the second; a source that a dispatch of the same submission
//! writes first was read as it was before it; and a destination the
//! submissions in the air still read changed under them (where its host copy
//! has one side only, `crate::shadow::card_all`).
//!
//! Now the list copies, in the destination's host copy: out of the source's
//! host copy where shaders write that one, else out of upload memory of the
//! list that takes the source's bytes when the list is submitted (a source
//! shaders never wrote is the title's CPU's, or a copy's put there earlier in
//! the submission). What is written there is a shader's write from then on:
//! the bytes are declared, and what the card made of them is put into title
//! memory before the title is told of the submission.
//!
//! Title memory takes the copy at submission as well, as it did: fills of
//! upload memory, textures and host copies that lie over the same bytes read
//! it there. The reference of the destination's host copy takes the same
//! bytes ([`Shadow::placed_copy`]), so what the landing finds is what the card
//! made of them afterwards (a counter copied to zero and counted up; a source
//! that a shader wrote in between), and nothing is sent up over it. Where
//! flights in the air may write the source or the destination this is left to
//! the landing: what they wrote is not in title memory yet, and what they
//! will put there must not stand over this copy's bytes. If a step of the
//! submission reads the destination on the CPU, it waits for them instead
//! ([`Placed::waits`]).
//!
//! Copies to memory that has no host copy yet are done as before: nothing on
//! the card has read or written it. So are those of more than 8 MiB out of
//! memory shaders do not write (streaming).

use super::*;
use crate::shadow::Shadow;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_COPIES_IN_PLACE").is_none_or(|v| v != "0"))
}

/// The most bytes copied out of memory shaders do not write.
const MOST: usize = 8 << 20;

/// Since the last frame-rate line: copies at their place, their bytes, those
/// out of a host copy, texture copies out of one, and fills that read a copy's
/// source ([`fill_placed_source`]).
pub(super) static STATS: [std::sync::atomic::AtomicU64; 5] = [const { std::sync::atomic::AtomicU64::new(0) }; 5];

/// What the CPU does at submission for a copy at its place in a list.
pub(super) struct Placed {
    pub(super) dst: usize,
    pub(super) src: usize,
    pub(super) len: usize,
    /// The destination's host copy.
    pub(super) shadow: std::sync::Arc<Shadow>,
    /// Upload memory the list copies from, to be given the source's bytes.
    from: Option<usize>,
}

impl Placed {
    /// Whether this placed copy reads from CPU upload memory instead of a
    /// source host copy on the card.
    pub(super) fn reads_upload(&self) -> bool {
        self.from.is_some()
    }

    /// Whether flights that write `written` are waited for.
    pub(super) fn waits(&self, written: &[(usize, usize)]) -> Waits {
        let source = touches(written, self.src, self.src + self.len);
        if source && self.from.is_some() {
            return Waits::Yes;
        }
        match source || touches(written, self.dst, self.dst + self.len) {
            true => Waits::ForReaders,
            false => Waits::No,
        }
    }

    /// At submission, in the order of the steps: the list's upload memory
    /// takes the source's bytes and, if `free` (no flight in the air may write
    /// source or destination), title memory at the destination does. Gives
    /// the bytes if it took them.
    pub(super) fn prepare(&self, free: bool) -> Option<Vec<u8>> {
        if !free && self.from.is_none() {
            return None;
        }
        let mut bytes = vec![0u8; self.len];
        // (What is not there reads as zeros, as any copy's source.)
        copy_mapped(bytes.as_mut_ptr(), self.src as *const u8, self.len, false);
        if let Some(to) = self.from {
            // SAFETY: the list's own upload memory of that many bytes.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to as *mut u8, self.len) };
        }
        if !free {
            return None;
        }
        copy_mapped(self.dst as *mut u8, bytes.as_ptr(), self.len, true);
        crate::watch::wrote(self.dst, self.len);
        // Title memory that is not all there was left alone.
        let mut there = vec![0u8; self.len];
        (read_into(self.dst as *const u8, &mut there) && there == bytes).then_some(bytes)
    }
}

/// Whether a copy waits for flights before its submission is prepared: not;
/// yes, as it takes a source on the CPU that they may write; or only if
/// another step of the submission reads its destination on the CPU.
pub(super) enum Waits {
    No,
    ForReaders,
    Yes,
}

/// Whether a step of `runs` reads one of `ranges` on the CPU.
pub(super) fn read_by(runs: &[&HostList], mut ranges: Vec<(usize, usize)>) -> bool {
    join_ranges(&mut ranges, []);
    runs.iter().any(|list| {
        list.deferred().copies.iter().any(|step| match step {
            &Step::Copy(_, src, len) | &Step::Fill(_, src, len, _) => touches(&ranges, src, src + len),
            Step::Texture(staging) => {
                let (at, len) = staging.memory();
                touches(&ranges, at, at + len)
            }
            &Step::Plane((at, len), _) => touches(&ranges, at, at.saturating_add(len)),
            Step::Host(_, (from, to)) => touches(&ranges, *from, *to),
            Step::Placed(p) => p.from.is_some() && touches(&ranges, p.src, p.src + p.len),
            _ => false,
        })
    })
}

/// Everything recorded so far is done, and seen, before what follows.
///
/// # Safety
/// An open list.
unsafe fn wait_for_all(host: &Host, list: &ID3D12GraphicsCommandList) {
    static ENHANCED: OnceLock<bool> = OnceLock::new();
    let enhanced = *ENHANCED.get_or_init(|| {
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
        // SAFETY: a feature structure of its size.
        let known = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS12,
                (&raw mut o).cast(),
                size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS12>() as u32,
            )
        };
        known.is_ok() && o.EnhancedBarriersSupported.as_bool()
    });
    // SAFETY: the caller's.
    unsafe {
        if enhanced && let Ok(list) = list.cast::<ID3D12GraphicsCommandList7>() {
            let all = [D3D12_GLOBAL_BARRIER {
                SyncBefore: D3D12_BARRIER_SYNC_ALL,
                SyncAfter: D3D12_BARRIER_SYNC_ALL,
                AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
                AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
            }];
            list.Barrier(&[D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_GLOBAL,
                NumBarriers: 1,
                Anonymous: D3D12_BARRIER_GROUP_0 {
                    pGlobalBarriers: all.as_ptr(),
                },
            }]);
            return;
        }
        let alias = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Aliasing: std::mem::ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER {
                    pResourceBefore: std::mem::ManuallyDrop::new(None),
                    pResourceAfter: std::mem::ManuallyDrop::new(None),
                }),
            },
        };
        let uav = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                    pResource: std::mem::ManuallyDrop::new(None),
                }),
            },
        };
        list.ResourceBarrier(&[alias, uav]);
    }
}

/// The host copy of `[src, src + len)` if shaders write it: what it holds at
/// a place in a list is not what title memory holds at submission.
fn shaders_own(src: usize, len: usize) -> Option<std::sync::Arc<Shadow>> {
    crate::shadow::peek(src as u64, len as u64).filter(|s| owned(s.written(), s.in_place(), s.stores_kept(), crate::memory::size_copies()))
}

/// Whether a source's host copy is the shaders' ([`shaders_own`]): written by
/// declared shader writes, or (`by_address`, `VICTORY_BVH_SIZE_COPY=1`)
/// stored in by address without being declared, as the ray-tracing builder
/// stores compacted sizes; never one that is title memory itself.
fn owned(written: bool, in_place: bool, stores_kept: bool, by_address: bool) -> bool {
    !in_place && (written || (by_address && stores_kept))
}

/// `VICTORY_BVH_SIZE_COPY=1`: a copy of at most this many bytes out of the
/// builder's sizes, into memory without a host copy, goes behind its list.
const LATE_MOST: usize = 64;

impl HostList {
    /// `VICTORY_BVH_SIZE_COPY=1` (after VIctory-NVIDIA `1788f11`): whether a
    /// copy that cannot be placed is one of the builder's compacted sizes into
    /// memory the card does not hold (the title's own objects, which its CPU
    /// reads). Then it is done when the list has run, from title memory, which
    /// by then holds what the builder stored; at submission it read the size
    /// of an older structure, and compaction copies overran their room.
    pub(crate) fn late_size_copy(dst: usize, src: usize, len: usize) -> bool {
        if !crate::memory::size_copies()
            || len > LATE_MOST
            || crate::shadow::peek(dst as u64, len as u64).is_some_and(|s| !s.in_place())
        {
            return false;
        }
        let source = crate::shadow::peek(src as u64, len as u64);
        let sized = match &source {
            None => crate::memory::in_size_pages(src as u64, len as u64),
            // `VICTORY_BVH_SIZE_INPLACE=1`: title memory read in place has no
            // host copy for shaders to own, but the builder's size stores
            // land in it all the same; its size pages count as for memory
            // without a copy.
            Some(s) if s.in_place() && crate::memory::size_inplace() => crate::memory::in_size_pages(src as u64, len as u64),
            Some(s) => owned(s.written(), s.in_place(), s.stores_kept(), true),
        };
        if !sized {
            let class = match &source {
                None => 0,
                Some(s) => {
                    let pending = s.writes_pending_in(src, src + len);
                    match (s.in_place(), pending) {
                        (true, true) => 1,
                        (true, false) if crate::memory::in_size_pages(src as u64, len as u64) => 5,
                        (true, false) => 2,
                        (false, true) => 3,
                        (false, false) => 4,
                    }
                }
            };
            crate::memory::small_copy_classed(class, dst, src, len);
        }
        let late = sized || crate::memory::small_copies_late();
        crate::memory::size_copy_counted(late);
        late
    }
}

/// `VICTORY_FILL_PLACED_SOURCE=1`: a fill of upload memory behind a copy at
/// its place out of upload memory (the title CPU's bytes), in the same list,
/// that wholly holds the fill's bytes reads them at the copy's source.
///
/// With flights in the air that declare the destination written (the same
/// copy of earlier frames), [`Placed::prepare`] leaves title memory there
/// alone, and the fill waited for the flights (20 to 50 ms a frame with ray
/// tracing on, Series X). The copy's list takes its source's bytes at
/// submission; the fill takes the same bytes there, as long as nothing in
/// between writes either.
pub(super) fn fill_placed_source() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_FILL_PLACED_SOURCE"))
}

/// The steps looked back at for [`source_for_fill`].
const LOOK_BACK: usize = 512;

/// What a step of a list does, for [`source_for_fill`].
#[derive(Clone, Copy, Debug)]
pub(super) enum Seen {
    /// Writes title memory (or its host copies) over `[from, to)`.
    Writes(usize, usize),
    /// A copy at its place: `cpu` if out of upload memory.
    Placed { dst: usize, src: usize, len: usize, cpu: bool },
    /// May write anything.
    Anything,
    /// Writes no title memory.
    Nothing,
}

/// For a fill of `[src, src + len)` recorded after `steps` (oldest first):
/// where to read its bytes instead, if the latest step that writes them is
/// a copy at its place out of upload memory that holds them all, and nothing
/// after it writes them or its source.
pub(super) fn source_for_fill(steps: impl DoubleEndedIterator<Item = Seen>, src: usize, len: usize) -> Option<usize> {
    let fill = (src, src + len);
    let meet = |a: (usize, usize), b: (usize, usize)| a.0 < b.1 && b.0 < a.1;
    let mut after: Vec<(usize, usize)> = Vec::new();
    for seen in steps.rev().take(LOOK_BACK) {
        match seen {
            Seen::Anything => return None,
            Seen::Nothing => {}
            Seen::Writes(from, to) => {
                if meet((from, to), fill) {
                    return None;
                }
                after.push((from, to));
            }
            Seen::Placed { dst, src: from, len: n, cpu } => {
                let (to, source) = ((dst, dst + n), (from, from + n));
                if !meet(to, fill) {
                    after.push(to);
                    continue;
                }
                let inside = src >= dst && src + len <= dst + n;
                let clean = !meet(to, source) && !after.iter().any(|&w| meet(w, source));
                return (cpu && inside && clean).then(|| from + (src - dst));
            }
        }
    }
    None
}

impl HostList {
    /// Copies `len` bytes of title memory at `src` to `dst`, at this place of
    /// the list (see the file). `false` if it is to be done at submission.
    pub(crate) fn place_copy(&self, dst: usize, src: usize, len: usize) -> bool {
        if !on() {
            return false;
        }
        let Some(host) = host() else {
            return false;
        };
        let Some(to) = crate::shadow::peek(dst as u64, len as u64).filter(|s| !s.in_place()) else {
            return false;
        };
        let own = shaders_own(src, len);
        let scratch = match &own {
            Some(_) => None,
            None if len <= MOST => match self.scratch_at(len as u64) {
                Some(scratch) => Some(scratch),
                None => return false,
            },
            None => return false,
        };
        let at = to.offset(dst as u64);
        // What the title's CPU wrote around and under it so far goes first.
        to.refresh(self, dst as u64, len as u64);
        // SAFETY (both): an open list; live buffers (the list holds the
        // copies and its scratch memory), ranges inside them.
        unsafe { wait_for_all(host, &self.list) };
        match (&own, &scratch) {
            (Some(from), _) => {
                from.refresh(self, src as u64, len as u64);
                let offset = from.offset(src as u64);
                if from.buffer.as_raw() == to.buffer.as_raw() {
                    let Some(between) = self.between(host, len as u64) else {
                        return false;
                    };
                    unsafe {
                        self.list.CopyBufferRegion(&between, 0, &from.buffer, offset, len as u64);
                        self.list.ResourceBarrier(&[transition(&between, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                        wait_for_all(host, &self.list);
                        self.list.CopyBufferRegion(&to.buffer, at, &between, 0, len as u64);
                    }
                } else {
                    unsafe { self.list.CopyBufferRegion(&to.buffer, at, &from.buffer, offset, len as u64) };
                }
                STATS[2].fetch_add(1, Ordering::Relaxed);
            }
            (None, Some((from, offset, _))) => unsafe {
                self.list.CopyBufferRegion(&to.buffer, at, from, *offset, len as u64);
            },
            (None, None) => return false,
        }
        unsafe { wait_for_all(host, &self.list) };
        STATS[0].fetch_add(1, Ordering::Relaxed);
        STATS[1].fetch_add(len as u64, Ordering::Relaxed);
        to.gpu_writes(self, dst as u64, len as u64);
        let mut deferred = self.deferred();
        deferred.copies.push(Step::Placed(Placed {
            dst,
            src,
            len,
            shadow: to,
            from: scratch.map(|s| s.2 as usize),
        }));
        deferred.title_written();
        self.changed_something();
        true
    }

    /// For a copy of `[src, src + len)` into a texture: a buffer (readable by
    /// copies) that holds what shaders wrote there, at this place of the list.
    /// `None` where shaders do not write it.
    pub(crate) fn place_source(&self, src: usize, len: usize) -> Option<ID3D12Resource> {
        if !on() {
            return None;
        }
        let host = host()?;
        let from = shaders_own(src, len)?;
        let between = self.between(host, len as u64)?;
        from.refresh(self, src as u64, len as u64);
        STATS[3].fetch_add(1, Ordering::Relaxed);
        // SAFETY: an open list; live buffers, ranges inside them.
        unsafe {
            wait_for_all(host, &self.list);
            self.list.CopyBufferRegion(&between, 0, &from.buffer, from.offset(src as u64), len as u64);
            self.list.ResourceBarrier(&[transition(&between, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            wait_for_all(host, &self.list);
        }
        Some(between)
    }

    /// A buffer on the card for this recording alone.
    fn between(&self, host: &Host, len: u64) -> Option<ID3D12Resource> {
        let buffer = host.uav_buffer(len.next_multiple_of(1 << 16))?;
        name(&buffer, || "bytes between copies".into());
        self.keep(&buffer);
        Some(buffer)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn by_address_sources_are_the_shaders_only_when_asked() {
        // (written, in place, stores kept, switch)
        assert!(super::owned(true, false, false, false));
        assert!(!super::owned(true, true, false, false));
        assert!(!super::owned(false, false, true, false));
        assert!(super::owned(false, false, true, true));
        assert!(!super::owned(false, true, true, true));
        assert!(!super::owned(false, false, false, true));
    }

    use super::{Seen, source_for_fill};

    fn cpu(dst: usize, src: usize, len: usize) -> Seen {
        Seen::Placed { dst, src, len, cpu: true }
    }

    #[test]
    fn a_fill_behind_a_copy_out_of_upload_memory_reads_its_source() {
        let at = |steps: &[Seen], src, len| source_for_fill(steps.iter().copied(), src, len);
        // Wholly inside: the matching place in the source.
        assert_eq!(at(&[cpu(2000, 9000, 0x20)], 2000, 0x20), Some(9000));
        assert_eq!(at(&[cpu(2000, 9000, 0x40), Seen::Nothing], 2010, 0x10), Some(9010));
        // Not behind any copy, or a copy elsewhere.
        assert_eq!(at(&[], 2000, 8), None);
        assert_eq!(at(&[cpu(5000, 9000, 0x20)], 2000, 8), None);
        // Partly inside.
        assert_eq!(at(&[cpu(2000, 9000, 0x20)], 1990, 0x20), None);
        assert_eq!(at(&[cpu(2000, 9000, 0x20)], 2010, 0x20), None);
        // A copy out of a host copy on the card: the CPU has no such bytes.
        assert_eq!(at(&[Seen::Placed { dst: 2000, src: 9000, len: 0x20, cpu: false }], 2000, 0x20), None);
        // Written after the copy: the fill's bytes, or the copy's source.
        assert_eq!(at(&[cpu(2000, 9000, 0x20), Seen::Writes(2008, 2010)], 2000, 0x20), None);
        assert_eq!(at(&[cpu(2000, 9000, 0x20), Seen::Writes(9010, 9018)], 2000, 0x20), None);
        assert_eq!(at(&[cpu(2000, 9000, 0x20), cpu(9000, 7000, 8)], 2000, 0x20), None);
        // Written elsewhere after it: still read there.
        assert_eq!(at(&[cpu(2000, 9000, 0x20), Seen::Writes(4000, 4100), cpu(6000, 7000, 8)], 2000, 0x20), Some(9000));
        // A newer copy over the fill decides.
        assert_eq!(at(&[cpu(2000, 9000, 0x20), cpu(2000, 8000, 0x20)], 2000, 0x20), Some(8000));
        assert_eq!(at(&[cpu(2000, 9000, 0x20), cpu(2000, 8000, 0x10)], 2000, 0x20), None);
        // Anything in between, or a copy onto its own source.
        assert_eq!(at(&[cpu(2000, 9000, 0x20), Seen::Anything], 2000, 0x20), None);
        assert_eq!(at(&[cpu(2000, 2010, 0x20)], 2000, 0x10), None);
        // Too far back.
        let mut far = vec![cpu(2000, 9000, 0x20)];
        far.extend(std::iter::repeat_n(Seen::Nothing, super::LOOK_BACK));
        assert_eq!(at(&far, 2000, 0x20), None);
    }

    /// What copies with two sides cost to make (ignored: a measurement for
    /// `VICTORY_CARD_ALL`): buffers of 64 KiB on the card and in the PC's
    /// memory.
    #[test]
    #[ignore]
    fn small_buffers_cost() {
        let Some(host) = super::host() else {
            return;
        };
        const N: usize = 1000;
        let used = || host.video_memory().map_or(0, |m| m[1] >> 20);
        let before = used();
        let t = std::time::Instant::now();
        let card: Vec<_> = (0..N).map(|_| host.uav_buffer(1 << 16)).collect();
        let card_us = t.elapsed().as_micros() as f64 / N as f64;
        let after = used();
        let t = std::time::Instant::now();
        let pc: Vec<_> = (0..N).map(|_| host.shared_buffer(1 << 16)).collect();
        let pc_us = t.elapsed().as_micros() as f64 / N as f64;
        println!(
            "{N} buffers of 64 KiB: on the card {card_us:.0} us each, {} MB of its memory; in the PC's memory {pc_us:.0} us each",
            after.saturating_sub(before)
        );
        drop((card, pc));
    }
}
