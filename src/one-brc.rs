use std::{
    collections::HashMap,
    env,
    fs::File,
    io::{BufRead, BufReader},
    process::ExitCode,
};

/*
Input value ranges are as follows:

Station name: non null UTF-8 string of min length 1 character and max length 100 bytes (i.e. this could be 100 one-byte characters, or 50 two-byte characters, etc.)
Temperature value: non null double between -99.9 (inclusive) and 99.9 (inclusive), always with one fractional digit
*/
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

/// read file in 64k chunks
const BUF_SIZE: usize = 64 * 1024;

/// Read a delimited file with the format 'city-name;temperature'
/// Write out a delimited file with the format 'city-name;min;mean;max'
fn main() -> Result<(), ExitCode> {
    let args = env::args().collect::<Vec<_>>();
    if args.len() < 2 {
        println!("Missing input file!");
        println!("Usage: one-brc input-file");
        return Err(ExitCode::FAILURE);
    }

    let file = File::open(&args[1]).unwrap();

    let num_threads: usize = std::env::var("NTHREADS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        });

    let lines = BufReader::with_capacity(BUF_SIZE, file)
        .lines()
        .map(|r| r.unwrap())
        .collect::<Vec<String>>();

    let per_thread_chunk_size = lines.len().div_ceil(num_threads);

    println!("threads: {num_threads}\tper_thread_chunk_size: {per_thread_chunk_size}");

    let results: Vec<HashMap<String, Stats>> = std::thread::scope(|s| {
        let handles: Vec<_> = lines
            .chunks(per_thread_chunk_size)
            .map(|chunk| {
                s.spawn(move || {
                    let mut map = HashMap::<String, Stats>::with_capacity(10_000);

                    for line in chunk {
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
                })
            })
            .collect();

        // Join all handles and collect results
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    // Merge all hashmaps from all threads
    let mut final_map = HashMap::<String, Stats>::new();
    for thread_map in results {
        for (city, stats) in thread_map {
            final_map
                .entry(city)
                .and_modify(|existing| existing.merge(&stats))
                .or_insert(stats);
        }
    }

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
    println!(); // Add newline at end

    Ok(())
}
