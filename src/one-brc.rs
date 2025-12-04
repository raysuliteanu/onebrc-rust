#![feature(portable_simd)]

use libc::{mmap, off_t};
use std::simd::{prelude::*, u8x16};
use std::{
    collections::HashMap,
    env,
    fs::File,
    io::{self},
    mem::ManuallyDrop,
    os::fd::{AsRawFd, FromRawFd, RawFd},
    ptr,
    sync::atomic::{AtomicUsize, Ordering},
};

#[derive(Debug)]
struct Stats<'a> {
    station: &'a str,
    cnt: u32,
    min: f32,
    max: f32,
    sum: f32,
}

impl<'a> Stats<'a> {
    fn new(station: &'a str, temp: f32) -> Self {
        Self {
            station,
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

fn bytes_to_str(src: &[u8], start: usize, len: usize) -> &str {
    unsafe { str::from_utf8_unchecked(&src[start..start + len]) }
}

fn hash_str(s: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64; // FNV-1a offset basis
    for byte in s.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3); // FNV-1a prime
    }
    hash
}

fn bytes_to_f32(src: &[u8], start: usize, len: usize) -> f32 {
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
    result += (bytes[i] - b'0') as f32 * 0.1;

    if negative { -result } else { result }
}

fn find_delims_simd(data: &[u8]) -> (usize, usize) {
    const LANES: usize = 16;
    let semicolon = u8x16::splat(b';');
    let newline = u8x16::splat(b'\n');

    let mut i = 0;
    let mut semi_pos = None;

    // SIMD scan
    while i + LANES <= data.len() {
        let chunk = u8x16::from_slice(&data[i..i + LANES]);

        // Compare all bytes at once
        let semi_mask = chunk.simd_eq(semicolon);
        let newl_mask = chunk.simd_eq(newline);

        // Convert masks to bitmasks
        let semi_bits = semi_mask.to_bitmask();
        let newl_bits = newl_mask.to_bitmask();

        // Find semicolon if we haven't yet
        if semi_pos.is_none() && semi_bits != 0 {
            semi_pos = Some(i + semi_bits.trailing_zeros() as usize);
        }

        // Find newline (must come after semicolon)
        if let Some(semi_pos) = semi_pos
            && newl_bits != 0
        {
            let newl = i + newl_bits.trailing_zeros() as usize;
            return (semi_pos, newl);
        }

        i += LANES;
    }

    // Scalar fallback for remaining bytes
    let semi = if let Some(pos) = semi_pos {
        pos
    } else {
        i + data[i..].iter().position(|&b| b == b';').unwrap()
    };

    let newl = data[semi + 1..].iter().position(|&b| b == b'\n').unwrap() + semi + 1;

    (semi, newl)
}

/// read `data` from start to end looking for "station;temp\n" and saving
/// to HashMap(station, delim)
fn process_chunk(data: &[u8]) -> HashMap<u64, Stats<'_>> {
    let mut map = HashMap::<u64, Stats>::with_capacity(10_000);
    let mut start = 0usize;
    loop {
        if start >= data.len() {
            break;
        }

        let (semi_offset, newl_offset) = find_delims_simd(&data[start..]);

        let station = bytes_to_str(data, start, semi_offset);
        let hash = hash_str(station);

        let temp = bytes_to_f32(data, start + semi_offset + 1, newl_offset - semi_offset - 1);

        start = start + newl_offset + 1;

        if let Some(stats) = map.get_mut(&hash) {
            stats.cnt += 1;
            stats.sum += temp;
            stats.min = stats.min.min(temp);
            stats.max = stats.max.max(temp);
        } else {
            map.insert(hash, Stats::new(station, temp));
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

fn main() {
    let args = env::args().collect::<Vec<_>>();
    if args.len() < 2 {
        println!("Missing input file!");
        println!("Usage: one-brc input-file");
        panic!("Missing input file");
    }

    let num_threads: usize = std::env::var("NTHREADS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        });

    let file = File::open(&args[1]).unwrap();

    let data = Mmap::new(file);
    let file_size = data.len;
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
    let results: Vec<HashMap<u64, Stats>> = std::thread::scope(|s| {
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
    let mut final_map = HashMap::<u64, Stats>::new();
    for thread_map in results {
        for (station, stats) in thread_map {
            if let Some(existing_stats) = final_map.get_mut(&station) {
                existing_stats.merge(&stats);
            } else {
                final_map.insert(station, stats);
            }
        }
    }

    let mut items = final_map.iter().collect::<Vec<_>>();
    items.sort_by_key(|&(_, stats)| stats.station);

    if env::var("PRINT").is_ok() {
        for (_, stats) in items {
            println!(
                "{}={:.1}/{:.1}/{:.1}",
                stats.station,
                stats.min,
                stats.sum / (stats.cnt as f32),
                stats.max,
            );
        }
    }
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
    fn new(file: File) -> Self {
        let raw_fd = file.as_raw_fd();
        let len = file_len(raw_fd).unwrap() as usize;
        let map_offset = 0;
        unsafe {
            let ptr = mmap(
                ptr::null_mut(),
                len as libc::size_t,
                libc::PROT_READ,
                libc::MAP_SHARED,
                raw_fd,
                map_offset as off_t,
            );

            if ptr == libc::MAP_FAILED {
                let err = io::Error::last_os_error();
                panic!("{err:?}");
            } else {
                // Hint to kernel: sequential access pattern with aggressive readahead
                libc::madvise(ptr, len, libc::MADV_SEQUENTIAL);
                libc::madvise(ptr, len, libc::MADV_WILLNEED);
                Self::from_raw_parts(ptr, len, map_offset)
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
