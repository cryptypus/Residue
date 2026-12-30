//! Writes records into the memory shared with Residue. Many threads write at once and never wait for each other.

use core::{
    mem::MaybeUninit,
    ptr,
    sync::atomic::{AtomicU32, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}},
};

use residue_wire::{ASKS, COMPLETE, FILLER, HEADER, MOST_ARGS, MOST_TEXT, PATIENCE, RECORD, RING, Record, Shared};

use crate::nt;

static SHARED: AtomicUsize = AtomicUsize::new(0);

pub fn set(address: usize) {
    SHARED.store(address, Release);
}

pub fn shared() -> Option<&'static Shared> {
    // SAFETY: only set to memory that stays mapped until the app ends. All of it is atomic.
    unsafe { (SHARED.load(Acquire) as *const Shared).as_ref() }
}

/// None if nobody listens. Then every call goes straight through.
pub fn watching() -> Option<&'static Shared> {
    let shared = shared().filter(|shared| shared.is_on.load(Relaxed) == 1)?;
    if nt::interrupt_time().saturating_sub(shared.beat.load(Relaxed)) > PATIENCE {
        shared.lost.fetch_add(1, Relaxed);
        return None;
    }
    Some(shared)
}

/// Names that belong to a call, on the stack of the thread that makes it.
pub struct Text {
    bytes: MaybeUninit<[u8; MOST_TEXT]>,
    length: usize,
}

impl Text {
    pub const fn new() -> Self {
        Self { bytes: MaybeUninit::uninit(), length: 0 }
    }

    /// Copies from anywhere. An address that is wrong is Windows' problem, not ours.
    pub fn add(&mut self, arg: usize, address: usize, length: usize) {
        let at = self.length;
        let room = MOST_TEXT.saturating_sub(at + 4) & !1;
        let taken = if length > room { room } else { length };
        if taken == 0 || address == 0 {
            return;
        }
        let bytes = self.bytes.as_mut_ptr().cast::<u8>();
        // SAFETY: `at + 4 + taken` is within the buffer, as computed above.
        unsafe {
            if !crate::peek(address, bytes.add(at + 4), taken) {
                return;
            }
            bytes.add(at).write(arg as u8);
            bytes.add(at + 1).write(u8::from(taken < length));
            bytes.add(at + 2).cast::<u16>().write_unaligned(taken as u16);
        }
        // The next one begins at an even place.
        let end = at + 4 + taken;
        if end & 1 == 1 && end < MOST_TEXT {
            // SAFETY: checked just now.
            unsafe { bytes.add(end).write(0) };
        }
        self.length = (end + 1) & !1;
    }
}

pub struct Call<'a> {
    pub spec: u16,
    pub start: u64,
    pub end: u64,
    pub result: u64,
    pub args: &'a [u64; MOST_ARGS],
    pub count: usize,
    pub frames: *const usize,
    pub frame_count: usize,
    pub text: &'a Text,
}

/// Reserves room. If Residue is behind, the app waits a little for it. After that the record is lost, and counted.
fn reserve(shared: &Shared, size: usize) -> Option<u64> {
    let mut patience = 50;
    loop {
        let head = shared.head.load(Relaxed);
        let to_end = RING - (head as usize & (RING - 1));
        let filler = if to_end < size { to_end } else { 0 };
        let next = head + (filler + size) as u64;
        if next.wrapping_sub(shared.tail.load(Acquire)) > RING as u64 {
            if patience == 0 || watching().is_none() {
                shared.lost.fetch_add(1, Relaxed);
                return None;
            }
            patience -= 1;
            pause(10_000);
            continue;
        }
        if shared.head.compare_exchange_weak(head, next, AcqRel, Relaxed).is_err() {
            continue;
        }
        if filler > 0 {
            // SAFETY: this part is ours until it is marked as complete. It is at least 8 bytes long.
            unsafe {
                let record = place(shared, head);
                record.add(4).cast::<u16>().write(FILLER);
                (*record.cast::<AtomicU32>()).store(COMPLETE | filler as u32, Release);
            }
        }
        return Some(head + filler as u64);
    }
}

/// # Safety
/// The position must have been reserved.
unsafe fn place(shared: &Shared, position: u64) -> *mut u8 {
    // SAFETY: the ring follows the header, and the mask keeps the place inside of it.
    unsafe { ptr::from_ref(shared).cast_mut().cast::<u8>().add(HEADER + (position as usize & (RING - 1))) }
}

pub fn write(shared: &Shared, call: &Call) {
    let size = (RECORD + (call.count + call.frame_count) * 8 + call.text.length + 7) & !7;
    let Some(position) = reserve(shared, size) else { return };
    // SAFETY: the room was reserved for this record alone, and everything written adds up to `size`.
    unsafe {
        let at = place(shared, position);
        let record = at.cast::<Record>();
        ptr::addr_of_mut!((*record).spec).write(call.spec);
        ptr::addr_of_mut!((*record).args).write(call.count as u8);
        ptr::addr_of_mut!((*record).frames).write(call.frame_count as u8);
        ptr::addr_of_mut!((*record).position).write(position);
        ptr::addr_of_mut!((*record).thread).write(crate::thread());
        ptr::addr_of_mut!((*record).text).write(call.text.length as u32);
        ptr::addr_of_mut!((*record).start).write(call.start);
        ptr::addr_of_mut!((*record).end).write(call.end);
        ptr::addr_of_mut!((*record).result).write(call.result);
        let mut next = at.add(RECORD).cast::<u64>();
        for index in 0..call.count {
            next.write(*call.args.as_ptr().add(index));
            next = next.add(1);
        }
        for index in 0..call.frame_count {
            next.write(call.frames.add(index).read() as u64);
            next = next.add(1);
        }
        ptr::copy_nonoverlapping(call.text.bytes.as_ptr().cast::<u8>(), next.cast::<u8>(), call.text.length);
        (*at.cast::<AtomicU32>()).store(COMPLETE | size as u32, Release);
    }
}

pub fn pause(time: i64) {
    let time = -time;
    // SAFETY: only reads our variable.
    unsafe { nt::NtDelayExecution(0, &raw const time) };
}

/// Tells Residue about a child that has not begun yet, and waits until it was looked after.
pub fn ask(shared: &Shared, process: u32) {
    let mut patience = 20_000;
    for index in 0..ASKS {
        // SAFETY: the index is within the array.
        let ask = unsafe { shared.asks.as_ptr().add(index).as_ref().unwrap_unchecked() };
        if ask.process.compare_exchange(0, process, AcqRel, Relaxed).is_err() {
            continue;
        }
        while ask.answered.load(Acquire) != process && patience > 0 && watching().is_some() {
            patience -= 1;
            pause(5_000);
        }
        ask.process.store(0, Release);
        return;
    }
}
