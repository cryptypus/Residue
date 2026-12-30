//! Read-only Mach memory inspection. macOS decides which task ports may be acquired.
use std::ffi::c_void;

pub const PAGE: u64 = 4096;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Private, Mapped, Image }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub address: u64, pub size: u64, pub area: u64, pub kind: Kind,
    pub can_write: bool, pub can_run: bool,
}

// vm_region.h specifies four-byte packing, including on arm64.
#[repr(C, packed(4))]
#[derive(Default)]
struct BasicInfo {
    protection: i32, max_protection: i32, inheritance: u32,
    shared: u32, reserved: u32, offset: u64, behavior: i32, wired: u16,
}
unsafe extern "C" {
    fn mach_vm_region(task: u32, address: *mut u64, size: *mut u64, flavor: i32,
        info: *mut i32, count: *mut u32, object: *mut u32) -> i32;
    fn mach_vm_read_overwrite(task: u32, address: u64, size: u64, data: u64, read: *mut u64) -> i32;
    fn mach_port_deallocate(task: u32, port: u32) -> i32;
    fn proc_regionfilename(pid: i32, address: u64, buffer: *mut c_void, size: u32) -> i32;
}

// libc's stable Mach ABI binding is already a dependency; no additional FFI crate is needed.
#[allow(deprecated)]
fn own_task() -> u32 { unsafe { libc::mach_task_self() } }

pub struct Memory { task: u32, id: u32, pub is_32: bool }
impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: this object owns the send right returned by task_for_pid.
        unsafe { mach_port_deallocate(own_task(), self.task); }
    }
}
impl Memory {
    pub fn open(id: u32) -> Option<Self> {
        let pid = i32::try_from(id).ok().filter(|pid| *pid > 0)?;
        let mut task = 0;
        // SAFETY: valid output pointer; no bypass of task access policy.
        let result = unsafe { libc::task_for_pid(own_task(), pid, &mut task) };
        if result != 0 || task == 0 { return None; }
        Some(Self { task, id, is_32: false })
    }
    pub fn regions(&self) -> Vec<Region> {
        let mut regions = Vec::new();
        let mut address = 0;
        for _ in 0..200_000 {
            let mut size = 0;
            let mut info = BasicInfo::default();
            let mut count = (size_of::<BasicInfo>() / size_of::<i32>()) as u32;
            let mut object = 0;
            // SAFETY: the packed structure and count match VM_REGION_BASIC_INFO_64.
            let result = unsafe { mach_vm_region(self.task, &mut address, &mut size, 9,
                (&raw mut info).cast(), &mut count, &mut object) };
            if object != 0 { unsafe { mach_port_deallocate(own_task(), object); } }
            if result != 0 { break; }
            if info.protection & 1 != 0 {
                let file = self.file_of(address);
                regions.push(Region { address, size, area: address,
                    kind: if file.is_some() && info.protection & 4 != 0 { Kind::Image }
                        else if file.is_some() || info.shared != 0 { Kind::Mapped } else { Kind::Private },
                    can_write: info.protection & 2 != 0, can_run: info.protection & 4 != 0 });
            }
            match address.checked_add(size) { Some(next) if next > address => address = next, _ => break }
        }
        regions
    }
    pub fn read(&self, address: u64, buffer: &mut [u8]) -> bool {
        buffer.fill(0);
        let mut whole = true;
        for (index, part) in buffer.chunks_mut(PAGE as usize).enumerate() {
            let Some(at) = address.checked_add(index as u64 * PAGE) else { return false };
            let mut read = 0;
            // SAFETY: destination points to a live writable slice of exactly this size.
            let result = unsafe { mach_vm_read_overwrite(self.task, at, part.len() as u64,
                part.as_mut_ptr() as u64, &mut read) };
            if result != 0 || read != part.len() as u64 { part.fill(0); whole = false; }
        }
        whole
    }
    // Windows copy-on-write heuristics do not apply to Mach mappings.
    pub fn changed_pages(&self, _address: u64, _size: u64) -> usize { 0 }
    pub fn file_of(&self, address: u64) -> Option<String> {
        let mut buffer = [0u8; 4096];
        let length = unsafe { proc_regionfilename(self.id as i32, address, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if length <= 0 { return None; }
        let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
        (end > 0).then(|| String::from_utf8_lossy(&buffer[..end]).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_own_memory_and_rejects_invalid_addresses() {
        let marker = Box::new([0x42u8; 64]);
        let memory = Memory::open(std::process::id()).expect("own task port");
        let address = marker.as_ptr() as u64;
        let mut bytes = [0u8; 64];
        assert!(memory.read(address, &mut bytes));
        assert_eq!(bytes, *marker);
        assert!(memory.regions().iter().any(|r| address >= r.address && address < r.address + r.size));
        assert!(!memory.read(1, &mut bytes));
        assert_eq!(bytes, [0; 64]);
        assert!(Memory::open(0).is_none());
    }
}
