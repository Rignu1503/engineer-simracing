//! Read-only Windows Shared Memory reader for Assetto Corsa (AC1).
//! Uses OpenFileMappingW so it never creates phantom zeroed segments when AC1 is closed.

use std::ffi::OsStr;
use std::marker::PhantomData;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
};

use super::structs::{SPageFileGraphic, SPageFilePhysics, SPageFileStatic};

const PHYSICS_MAP: &str = r"Local\acpmf_physics";
const GRAPHICS_MAP: &str = r"Local\acpmf_graphics";
const STATIC_MAP: &str = r"Local\acpmf_static";

#[derive(Clone, Copy)]
pub struct RawAcSnapshot {
    pub physics: SPageFilePhysics,
    pub graphics: SPageFileGraphic,
    pub static_info: SPageFileStatic,
}

pub trait AcMemorySource: Send {
    fn open(&mut self) -> bool;
    fn is_open(&self) -> bool;
    fn read(&self) -> Option<RawAcSnapshot>;
    fn close(&mut self);
}

impl<T: AcMemorySource + ?Sized> AcMemorySource for Box<T> {
    fn open(&mut self) -> bool {
        (**self).open()
    }

    fn is_open(&self) -> bool {
        (**self).is_open()
    }

    fn read(&self) -> Option<RawAcSnapshot> {
        (**self).read()
    }

    fn close(&mut self) {
        (**self).close()
    }
}

struct MappingView<T: Copy> {
    name: String,
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    _marker: PhantomData<T>,
}

// Windows read-only mapping views are safe to transfer across threads owned by one adapter.
unsafe impl<T: Copy> Send for MappingView<T> {}

impl<T: Copy> MappingView<T> {
    fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            handle: ptr::null_mut(),
            view: MEMORY_MAPPED_VIEW_ADDRESS {
                Value: ptr::null_mut(),
            },
            _marker: PhantomData,
        }
    }

    fn is_open(&self) -> bool {
        !self.view.Value.is_null() && !self.handle.is_null()
    }

    fn open(&mut self) -> bool {
        if self.is_open() {
            return true;
        }
        let wide_name: Vec<u16> = OsStr::new(&self.name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ, 0, wide_name.as_ptr());
            if handle.is_null() {
                return false;
            }
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, size_of::<T>());
            if view.Value.is_null() {
                CloseHandle(handle);
                return false;
            }
            self.handle = handle;
            self.view = view;
            true
        }
    }

    fn read_copy(&self) -> Option<T> {
        if !self.is_open() {
            return None;
        }
        unsafe { Some(ptr::read_unaligned(self.view.Value as *const T)) }
    }

    fn close(&mut self) {
        unsafe {
            if !self.view.Value.is_null() {
                UnmapViewOfFile(self.view);
                self.view.Value = ptr::null_mut();
            }
            if !self.handle.is_null() {
                CloseHandle(self.handle);
                self.handle = ptr::null_mut();
            }
        }
    }
}

impl<T: Copy> Drop for MappingView<T> {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct AcSharedMemoryReader {
    physics: MappingView<SPageFilePhysics>,
    graphics: MappingView<SPageFileGraphic>,
    static_info: MappingView<SPageFileStatic>,
}

impl Default for AcSharedMemoryReader {
    fn default() -> Self {
        Self::new()
    }
}

impl AcSharedMemoryReader {
    pub fn new() -> Self {
        Self::with_names(PHYSICS_MAP, GRAPHICS_MAP, STATIC_MAP)
    }

    fn with_names(
        physics_name: impl Into<String>,
        graphics_name: impl Into<String>,
        static_name: impl Into<String>,
    ) -> Self {
        Self {
            physics: MappingView::new(physics_name),
            graphics: MappingView::new(graphics_name),
            static_info: MappingView::new(static_name),
        }
    }

    pub fn open(&mut self) -> bool {
        if self.physics.open() && self.graphics.open() && self.static_info.open() {
            return true;
        }
        self.close();
        false
    }

    pub fn is_open(&self) -> bool {
        self.physics.is_open() && self.graphics.is_open() && self.static_info.is_open()
    }

    pub fn read(&self) -> Option<RawAcSnapshot> {
        if !self.is_open() {
            return None;
        }
        Some(RawAcSnapshot {
            physics: self.physics.read_copy()?,
            graphics: self.graphics.read_copy()?,
            static_info: self.static_info.read_copy()?,
        })
    }

    pub fn close(&mut self) {
        self.physics.close();
        self.graphics.close();
        self.static_info.close();
    }
}

impl Drop for AcSharedMemoryReader {
    fn drop(&mut self) {
        self.close();
    }
}

impl AcMemorySource for AcSharedMemoryReader {
    fn open(&mut self) -> bool {
        AcSharedMemoryReader::open(self)
    }

    fn is_open(&self) -> bool {
        AcSharedMemoryReader::is_open(self)
    }

    fn read(&self) -> Option<RawAcSnapshot> {
        AcSharedMemoryReader::read(self)
    }

    fn close(&mut self) {
        AcSharedMemoryReader::close(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{FILE_MAP_WRITE, PAGE_READWRITE};

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileMappingW(
            hfile: HANDLE,
            lpfilemappingattributes: *const c_void,
            flprotect: u32,
            dwmaximumsizehigh: u32,
            dwmaximumsizelow: u32,
            lpname: *const u16,
        ) -> HANDLE;
    }

    static TEST_MAPPING_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TestSharedSegment<T: Copy> {
        name: String,
        handle: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
        _marker: PhantomData<T>,
    }

    impl<T: Copy> TestSharedSegment<T> {
        fn create(prefix: &str, value: T) -> Self {
            let seq = TEST_MAPPING_SEQ.fetch_add(1, Ordering::Relaxed);
            let name = format!(r"Local\fda_test_{prefix}_{}_{seq}", std::process::id());
            let wide_name: Vec<u16> = OsStr::new(&name)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            unsafe {
                let handle = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    ptr::null(),
                    PAGE_READWRITE,
                    0,
                    size_of::<T>() as u32,
                    wide_name.as_ptr(),
                );
                assert!(!handle.is_null(), "CreateFileMappingW failed for {name}");
                let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, size_of::<T>());
                assert!(!view.Value.is_null(), "MapViewOfFile failed for {name}");
                ptr::write_unaligned(view.Value as *mut T, value);
                Self {
                    name,
                    handle,
                    view,
                    _marker: PhantomData,
                }
            }
        }
    }

    impl<T: Copy> Drop for TestSharedSegment<T> {
        fn drop(&mut self) {
            unsafe {
                if !self.view.Value.is_null() {
                    UnmapViewOfFile(self.view);
                    self.view.Value = ptr::null_mut();
                }
                if !self.handle.is_null() {
                    CloseHandle(self.handle);
                    self.handle = ptr::null_mut();
                }
            }
        }
    }

    fn can_open_named_mapping(name: &str) -> bool {
        let wide_name: Vec<u16> = OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ, 0, wide_name.as_ptr());
            if handle.is_null() {
                false
            } else {
                CloseHandle(handle);
                true
            }
        }
    }

    #[test]
    fn unopened_reader_is_closed_and_close_is_idempotent() {
        let mut reader = AcSharedMemoryReader::with_names(
            r"Local\fda_nonexistent_physics_test",
            r"Local\fda_nonexistent_graphics_test",
            r"Local\fda_nonexistent_static_test",
        );
        assert!(!reader.is_open());
        assert!(reader.read().is_none());
        assert!(!reader.open());
        assert!(!reader.is_open());
        reader.close();
        assert!(!reader.is_open());
    }

    #[test]
    fn reader_close_and_drop_release_views_and_kernel_handles() {
        let mut physics: SPageFilePhysics = unsafe { std::mem::zeroed() };
        physics.packet_id = 77;
        physics.speed_kmh = 185.5;

        let mut graphics: SPageFileGraphic = unsafe { std::mem::zeroed() };
        graphics.status = 2;
        graphics.completed_laps = 3;

        let mut static_info: SPageFileStatic = unsafe { std::mem::zeroed() };
        static_info.max_rpm = 8200;

        let seg_p = TestSharedSegment::create("phys", physics);
        let seg_g = TestSharedSegment::create("gfx", graphics);
        let seg_s = TestSharedSegment::create("stat", static_info);

        let phys_name = seg_p.name.clone();
        let gfx_name = seg_g.name.clone();
        let stat_name = seg_s.name.clone();

        let mut reader = AcSharedMemoryReader::with_names(&phys_name, &gfx_name, &stat_name);
        assert!(reader.open());
        assert!(reader.is_open());

        let snap = reader.read().expect("snapshot should read while open");
        let read_packet = snap.physics.packet_id;
        let read_status = snap.graphics.status;
        let read_rpm = snap.static_info.max_rpm;
        assert_eq!(read_packet, 77);
        assert_eq!(read_status, 2);
        assert_eq!(read_rpm, 8200);

        // Drop the creator segments while reader still holds its handles: kernel mappings remain alive.
        drop(seg_p);
        drop(seg_g);
        drop(seg_s);
        assert!(can_open_named_mapping(&phys_name));
        assert!(reader.is_open());

        // Calling close() immediately unmaps views and closes the last handles.
        reader.close();
        assert!(!reader.is_open());
        assert!(reader.read().is_none());
        assert!(!can_open_named_mapping(&phys_name));
        assert!(!can_open_named_mapping(&gfx_name));
        assert!(!can_open_named_mapping(&stat_name));

        // Now verify Drop also releases the final kernel handles without explicit close().
        let seg_p2 = TestSharedSegment::create("phys_drop", physics);
        let seg_g2 = TestSharedSegment::create("gfx_drop", graphics);
        let seg_s2 = TestSharedSegment::create("stat_drop", static_info);
        let phys_name2 = seg_p2.name.clone();

        let mut reader2 =
            AcSharedMemoryReader::with_names(&phys_name2, &seg_g2.name, &seg_s2.name);
        assert!(reader2.open());
        drop(seg_p2);
        drop(seg_g2);
        drop(seg_s2);
        assert!(can_open_named_mapping(&phys_name2));

        drop(reader2);
        assert!(!can_open_named_mapping(&phys_name2));
    }
}
