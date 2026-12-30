//! Knows just enough machine code to move the begin of a function somewhere else. Whatever is not on its short list is refused.

#[cfg(target_arch = "x86_64")]
const IS_64: bool = true;
#[cfg(target_arch = "x86")]
const IS_64: bool = false;

/// How long the operand behind an instruction is, from its first byte on. None if it depends on where the code is.
fn operand(at: &[u8]) -> Option<usize> {
    let first = *at.first()?;
    let (mode, base) = (first >> 6, first & 7);
    if mode == 3 {
        return Some(1);
    }
    let scaled = usize::from(base == 4);
    if scaled == 1 && mode == 0 && *at.get(1)? & 7 == 5 {
        return None;
    }
    match mode {
        0 if base == 5 => (!IS_64).then_some(5),
        0 => Some(1 + scaled),
        1 => Some(2 + scaled),
        _ => Some(5 + scaled),
    }
}

/// The length of a simple instruction that works the same anywhere.
fn length(code: &[u8]) -> Option<usize> {
    let mut before = 0;
    let mut is_wide = false;
    if IS_64 && *code.first()? & 0xf0 == 0x40 {
        is_wide = code[0] & 8 != 0;
        before = 1;
    }
    let rest = code.get(before + 1..)?;
    let after = match *code.get(before)? {
        0x50..=0x57 | 0x90 => 0,
        0x8b | 0x89 | 0x8d | 0x33 | 0x31 | 0x85 | 0x3b | 0x2b | 0x03 | 0x0b | 0x23 => operand(rest)?,
        0x83 => operand(rest)? + 1,
        0x81 | 0xc7 => operand(rest)? + 4,
        0xb8..=0xbf if is_wide => 8,
        0xb8..=0xbf => 4,
        0x0f if matches!(*rest.first()?, 0xb6 | 0xb7) => 1 + operand(rest.get(1..)?)?,
        // Only on 32 bits: push a number, push from memory, and read a fixed address.
        0x6a if !IS_64 => 1,
        0x68 | 0xa1 if !IS_64 => 4,
        0xff if !IS_64 && *rest.first()? >> 3 & 7 == 6 => operand(rest)?,
        _ => return None,
    };
    Some(before + 1 + after)
}

pub const JUMP: usize = 5;

/// How many bytes to move so that a jump fits in their place.
pub fn begin(code: &[u8]) -> Option<usize> {
    let mut moved = 0;
    while moved < JUMP {
        moved += length(code.get(moved..)?)?;
    }
    (moved <= code.len()).then_some(moved)
}

/// The whole code of a call into the kernel, if it is the usual one.
#[cfg(target_arch = "x86_64")]
pub fn kernel_call(code: &[u8], _args: usize) -> Option<usize> {
    let is_usual = code.get(..4)? == [0x4c, 0x8b, 0xd1, 0xb8] && code.get(8..24)? == [0xf6, 0x04, 0x25, 0x08, 0x03, 0xfe, 0x7f, 0x01, 0x75, 0x03, 0x0f, 0x05, 0xc3, 0xcd, 0x2e, 0xc3];
    is_usual.then_some(24)
}

/// `mov eax, number; mov edx, address; call edx; ret bytes`. It says itself how many arguments there are.
#[cfg(target_arch = "x86")]
pub fn kernel_call(code: &[u8], args: usize) -> Option<usize> {
    let bytes = (args * 4) as u16;
    let ends_well = if bytes == 0 { *code.get(12)? == 0xc3 } else { *code.get(12)? == 0xc2 && code.get(13..15)? == bytes.to_le_bytes() };
    (code[0] == 0xb8 && code[5] == 0xba && code.get(10..12)? == [0xff, 0xd2] && ends_well).then_some(15)
}
