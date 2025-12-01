use std::{
    collections::HashMap,
    env,
    fs::File,
    io::{BufReader, Read},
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
    min: i32,
    max: i32,
    sum: i32,
}

impl Stats {
    fn new(temp: i32) -> Self {
        Self {
            cnt: 1,
            min: temp,
            max: temp,
            sum: temp,
        }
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
        Err(ExitCode::FAILURE)
    } else {
        match File::open(&args[1]) {
            Ok(file) => {
                let mut buffer = vec![0; BUF_SIZE];
                let mut reader = BufReader::with_capacity(BUF_SIZE, file);
                let mut map = HashMap::<String, Stats>::with_capacity(10_000);
                let mut chunk = 0;
                loop {
                    match reader.read(&mut buffer) {
                        Ok(cnt) => {
                            if cnt == 0 {
                                println!("eof");
                                break;
                            }

                            chunk += 1;
                            println!("processing chunk {chunk}");

                            let mut off = 0usize;
                            loop {
                                let nl_off = buffer[off..cnt]
                                    .iter()
                                    .position(|c| *c == b'\n')
                                    .unwrap_or(0);

                                if nl_off == 0 {
                                    // no newline so must be at end
                                    break;
                                }

                                let s = &mut buffer[off..off + nl_off].split(|c| *c == b';');
                                match (s.next(), s.next()) {
                                    (Some(c), Some(t)) => {
                                        let city = std::str::from_utf8(c)
                                            .unwrap_or("not utf8")
                                            .to_string();
                                        let temp = to_i32(t);

                                        map.entry(city)
                                            .and_modify(|v| {
                                                v.cnt += 1;
                                                v.sum += temp;
                                                if temp < v.min {
                                                    v.min = temp;
                                                } else if temp > v.max {
                                                    v.max = temp;
                                                }
                                            })
                                            .or_insert(Stats::new(temp));
                                    }
                                    _ => panic!("error at offset={off} map size={}", map.len()),
                                }

                                off = off + nl_off + 1;
                            }
                        }
                        Err(_) => return Err(ExitCode::FAILURE),
                    }
                }

                map.iter().for_each(|(city, stats)| {
                    println!(
                        "{city}:{};{};{}",
                        stats.min as f32 / 10.0,
                        (stats.sum as f32 / stats.cnt as f32) / 10.0,
                        stats.max as f32 / 10.0
                    );
                });

                Ok(())
            }
            Err(_) => Err(ExitCode::FAILURE),
        }
    }
}

fn to_i32(bytes: &[u8]) -> i32 {
    let mut result = 0i32;
    let mut negative = false;

    for (i, &b) in bytes.iter().enumerate() {
        if i == 0 && b == b'-' {
            negative = true;
            continue;
        }
        if b == b'.' {
            continue;
        }
        result = result * 10 + (b - b'0') as i32;
    }

    if negative {
        result = -result;
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toi32() {
        assert_eq!(999i32, to_i32("99.9".as_bytes()));
        assert_eq!(101i32, to_i32("10.1".as_bytes()));
        assert_eq!(-101i32, to_i32("-10.1".as_bytes()));
        assert_eq!(-11i32, to_i32("-1.1".as_bytes()));
    }
}
