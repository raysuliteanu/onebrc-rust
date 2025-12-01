use std::{collections::HashMap, env, fs::File, io::Read, process::ExitCode, thread};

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

/// Process a chunk of bytes, handling partial lines at boundaries
fn process_chunk(data: &[u8]) -> HashMap<String, Stats> {
    let mut map = HashMap::<String, Stats>::with_capacity(10_000);
    // SAFETY: rules say so
    let text = unsafe { std::str::from_utf8_unchecked(data) };

    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let (city, temp_str) = line.split_once(';').unwrap();
        let temp: f32 = temp_str.parse().unwrap();

        map.entry(city.to_string())
            .and_modify(|stats| {
                stats.cnt += 1;
                stats.sum += temp;
                stats.min = stats.min.min(temp);
                stats.max = stats.max.max(temp);
            })
            .or_insert(Stats::new(temp));
    }

    map
}

fn find_next_newline(data: &[u8], start: usize) -> Option<usize> {
    data[start..]
        .iter()
        .position(|&b| b == b'\n')
        .map(|p| start + p)
}

fn main() -> Result<(), ExitCode> {
    let args = env::args().collect::<Vec<_>>();
    if args.len() < 2 {
        println!("Missing input file!");
        println!("Usage: one-brc input-file");
        return Err(ExitCode::FAILURE);
    }

    let num_threads: usize = std::env::var("NTHREADS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or_else(|| {
            thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        });

    let mut file = File::open(&args[1]).unwrap();
    let file_size = file.metadata().unwrap().len() as usize;

    let mut data = Vec::with_capacity(file_size);
    file.read_to_end(&mut data).unwrap();

    let chunk_size = file_size / num_threads;

    println!("threads: {num_threads}\tfile_size: {file_size}\tchunk_size: {chunk_size}");

    // Find chunk boundaries at newlines
    // first chunk always starts at 0
    let mut boundaries = vec![0];
    for i in 1..num_threads {
        let approximate_pos = i * chunk_size;
        if let Some(newline_pos) = find_next_newline(&data, approximate_pos) {
            boundaries.push(newline_pos + 1); // Start after the newline
        }
    }
    // last boundary ends at file length
    boundaries.push(file_size);

    let data_ref = &data;
    let results: Vec<HashMap<String, Stats>> = thread::scope(|s| {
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

    // Merge all hashmaps from all threads ...
    let mut final_map = HashMap::<String, Stats>::new();
    for thread_map in results {
        for (city, stats) in thread_map {
            final_map
                .entry(city)
                .and_modify(|existing| existing.merge(&stats))
                .or_insert(stats);
        }
    }

    // ... and then sort the resulting map, per requirements
    // NOTE: tried converting HashMap to BTreeMap since that would result in a sorted map but
    // wasn't faster than sorting like this
    let mut items: Vec<_> = final_map.iter().collect();
    items.sort_by_key(|&(k, _)| k);

    for (city, stats) in items {
        print!(
            "{}={:.1}/{:.1}/{:.1},",
            city,
            stats.min,
            stats.sum / (stats.cnt as f32),
            stats.max,
        );
    }
    println!();

    Ok(())
}
