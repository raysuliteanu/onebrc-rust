use libc::{mmap, off_t};
use std::{
    collections::{BTreeMap, HashMap},
    env,
    error::Error,
    fs::File,
    io::{self},
    mem::ManuallyDrop,
    os::fd::{AsRawFd, FromRawFd, RawFd},
    ptr,
    sync::atomic::{AtomicUsize, Ordering},
};

#[derive(Debug)]
struct Stats {
    cnt: u32,
    min: f32,
    max: f32,
    sum: f32,
}

impl Stats {
    fn new(temp: f32) -> Self {
        Self {
            cnt: 1,
            min: temp,
            max: temp,
            sum: temp,
        }
    }

    fn merge(&mut self, other: &Stats) {
        self.cnt += other.cnt;
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
        self.sum += other.sum;
    }
}

fn offset_to_string(src: &[u8], start: usize, len: usize) -> &str {
    unsafe { str::from_utf8_unchecked(&src[start..start + len]) }
}

fn offset_to_f32(src: &[u8], start: usize, len: usize) -> f32 {
    fast_parse_f32(src, start, len)
}

fn fast_parse_f32(src: &[u8], start: usize, len: usize) -> f32 {
    let bytes = &src[start..start + len];
    let mut result = 0.0f32;
    let mut negative = false;
    let mut i = 0;

    if bytes[0] == b'-' {
        negative = true;
        i = 1;
    }

    // Parse integer part
    while i < len && bytes[i] != b'.' {
        result = result * 10.0 + (bytes[i] - b'0') as f32;
        i += 1;
    }

    // Skip '.'
    i += 1;

    // Parse decimal (always one digit for 1BRC)
    if i < len {
        result += (bytes[i] - b'0') as f32 * 0.1;
    }

    if negative { -result } else { result }
}

fn process_chunk(data: &[u8]) -> HashMap<&str, Stats> {
    let mut map = HashMap::<&str, Stats>::with_capacity(10_000);
    let mut start = 0usize;
    loop {
        if start >= data.len() {
            break;
        }

        let chunk = &data[start..];
        let len = unsafe {
            let ptr = libc::memchr(
                chunk.as_ptr() as *const libc::c_void,
                b';' as libc::c_int,
                chunk.len(),
            );
            if ptr.is_null() {
                panic!("semicolon not found");
            }
            (ptr as usize) - (chunk.as_ptr() as usize)
        };
        let station = offset_to_string(data, start, len);
        start = start + len + 1;

        let chunk = &data[start..];
        let len = unsafe {
            let ptr = libc::memchr(
                chunk.as_ptr() as *const libc::c_void,
                b'\n' as libc::c_int,
                chunk.len(),
            );
            if ptr.is_null() {
                panic!("newline not found");
            }
            (ptr as usize) - (chunk.as_ptr() as usize)
        };
        let temp: f32 = offset_to_f32(data, start, len);
        start = start + len + 1;

        if let Some(stats) = map.get_mut(&station) {
            stats.cnt += 1;
            stats.sum += temp;
            stats.min = stats.min.min(temp);
            stats.max = stats.max.max(temp);
        } else {
            map.insert(station, Stats::new(temp));
        }
    }

    map
}

fn find_next_newline(data: &[u8], start: usize) -> Option<usize> {
    data[start..]
        .iter()
        .position(|&b| b == b'\n')
        .map(|p| start + p)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = env::args().collect::<Vec<_>>();
    if args.len() < 2 {
        println!("Missing input file!");
        println!("Usage: one-brc input-file");
        return Err("Missing input file".into());
    }

    let num_threads: usize = std::env::var("NTHREADS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get().min(8))
                .unwrap_or(1)
        });

    let file = File::open(&args[1]).unwrap();
    let raw_fd = file.as_raw_fd();
    let file_size = file_len(raw_fd).unwrap() as usize;

    let data = Mmap::new(file_size, libc::PROT_READ, libc::MAP_SHARED, raw_fd, 0)?;

    let chunk_size = file_size / num_threads;

    println!("threads: {num_threads}\tfile_size: {file_size}\tchunk_size: {chunk_size}");

    // Find chunk boundaries at newlines
    let mut boundaries = vec![0];
    for i in 1..num_threads {
        let approximate_pos = i * chunk_size;
        if let Some(newline_pos) = find_next_newline(&data, approximate_pos) {
            boundaries.push(newline_pos + 1); // Start after the newline
        }
    }
    boundaries.push(file_size);

    let data_ref = &data;
    let results: Vec<HashMap<&str, Stats>> = std::thread::scope(|s| {
        let handles: Vec<_> = boundaries
            .windows(2)
            .map(|window| {
                let start = window[0];
                let end = window[1];
                s.spawn(move || process_chunk(&data_ref[start..end]))
            })
            .collect();

        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    // Merge all hashmaps from all threads
    let mut final_map = HashMap::<&str, Stats>::new();
    for thread_map in results {
        for (station, stats) in thread_map {
            if let Some(existing_stats) = final_map.get_mut(station) {
                existing_stats.merge(&stats);
            } else {
                final_map.insert(station, stats);
            }
        }
    }

    let mut items = final_map.iter().collect::<Vec<_>>();
    items.sort_by_key(|&(k, _)| k);

    for (station, stats) in final_map {
        print!(
            "{}={:.1}/{:.1}/{:.1},",
            station,
            stats.min,
            stats.sum / (stats.cnt as f32),
            stats.max,
        );
    }
    println!();

    Ok(())
}

pub struct Mmap {
    ptr: *mut libc::c_void,
    len: usize,
}

// SAFETY: Mmap is safe to send across threads because:
// - The memory mapping is read-only (PROT_READ)
// - The underlying file is immutable during processing
// - Raw pointers themselves don't have thread-safety issues, only their usage does
unsafe impl Send for Mmap {}

// SAFETY: Mmap is safe to share across threads because:
// - We only expose &[u8] through Deref, which is already Sync
// - The memory mapping is read-only (PROT_READ)
// - Multiple threads reading the same memory is safe
unsafe impl Sync for Mmap {}

impl Mmap {
    fn new(
        len: usize,
        prot: libc::c_int,
        flags: libc::c_int,
        file: RawFd,
        offset: u64,
    ) -> io::Result<Self> {
        let page_size = Mmap::page_size();
        let alignment = offset % page_size as u64;
        let aligned_offset = offset - alignment;
        let map_len = len + alignment as usize;
        let map_offset = alignment as usize;
        unsafe {
            let ptr = mmap(
                ptr::null_mut(),
                map_len as libc::size_t,
                prot,
                flags,
                file,
                aligned_offset as off_t,
            );

            if ptr == libc::MAP_FAILED {
                let err = io::Error::last_os_error();
                Err(err)
            } else {
                // Hint to kernel: sequential access pattern with aggressive readahead
                libc::madvise(ptr, map_len, libc::MADV_SEQUENTIAL);
                libc::madvise(ptr, map_len, libc::MADV_WILLNEED);
                Ok(Self::from_raw_parts(ptr, len, map_offset))
            }
        }
    }

    /// # Safety
    ///
    /// - `ptr` must point to the start of memory mapping that can be freed
    ///   using `munmap(2)` (i.e. returned by `mmap(2)` or `mremap(2)`)
    /// - The memory mapping at `ptr` must have a length of `len + offset`.
    /// - If `len + offset == 0` then the memory mapping must be of length 1.
    /// - `offset` must be less than the current page size.
    fn from_raw_parts(ptr: *mut libc::c_void, len: usize, offset: usize) -> Self {
        assert_eq!(ptr as usize % Mmap::page_size(), 0, "ptr not page-aligned");
        assert!(offset < Mmap::page_size(), "offset larger than page size");

        Self {
            ptr: unsafe { ptr.add(offset) },
            len,
        }
    }

    fn page_size() -> usize {
        static PAGE_SIZE: AtomicUsize = AtomicUsize::new(0);

        match PAGE_SIZE.load(Ordering::Relaxed) {
            0 => {
                let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize };

                PAGE_SIZE.store(page_size, Ordering::Relaxed);

                page_size
            }
            page_size => page_size,
        }
    }
}

use std::ops::Deref;

impl Deref for Mmap {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        unsafe { std::slice::from_raw_parts(self.ptr as *const u8, self.len) }
    }
}

impl Drop for Mmap {
    fn drop(&mut self) {
        unsafe {
            // Calculate the original pointer (before offset adjustment)
            let page_size = Mmap::page_size();
            let offset = self.ptr as usize % page_size;
            let original_ptr = (self.ptr as *mut u8).sub(offset) as *mut libc::c_void;
            let map_len = self.len + offset;

            libc::munmap(original_ptr, map_len);
        }
    }
}

fn file_len(file: RawFd) -> io::Result<u64> {
    // SAFETY: We must not close the passed-in fd by dropping the File we create,
    // we ensure this by immediately wrapping it in a ManuallyDrop.
    unsafe {
        let file = ManuallyDrop::new(File::from_raw_fd(file));
        Ok(file.metadata()?.len())
    }
}
