use clap::Parser;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const EPOCH: u64 = 1_288_834_974_657;
const MAX_SEQUENCE: u16 = 4095;

#[derive(Parser)]
#[command(version, about)]
enum Command {
    /// Generate IDs on a single worker using the system clock
    Generate {
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..32))]
        datacenter: u8,
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..32))]
        worker: u8,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
        count: u32,
    },
    /// Print the time and individual fields of a decimal ID
    Decode {
        #[arg(value_parser = clap::value_parser!(u64).range(..=i64::MAX as u64))]
        id: u64,
    },
}

#[derive(Debug, PartialEq)]
struct Fields {
    unix_ms: u64,
    datacenter: u8,
    worker: u8,
    sequence: u16,
}

impl Fields {
    fn decode(id: u64) -> Self {
        Self {
            unix_ms: EPOCH + (id >> 22),
            datacenter: ((id >> 17) & 31) as u8,
            worker: ((id >> 12) & 31) as u8,
            sequence: (id & 4095) as u16,
        }
    }

    // None means this millisecond has no remaining sequence numbers.
    fn next(&mut self, now: u64) -> Result<Option<u64>, &'static str> {
        if !(EPOCH..EPOCH + (1 << 41)).contains(&now) {
            return Err("timestamp outside the Snowflake range");
        }
        if now < self.unix_ms {
            return Err("clock moved backwards");
        }
        if now == self.unix_ms {
            if self.sequence == MAX_SEQUENCE {
                return Ok(None);
            }
            self.sequence += 1;
        } else {
            self.unix_ms = now;
            self.sequence = 0;
        }
        Ok(Some(
            ((now - EPOCH) << 22)
                | (u64::from(self.datacenter) << 17)
                | (u64::from(self.worker) << 12)
                | u64::from(self.sequence),
        ))
    }
}

fn run(command: Command) -> Result<(), &'static str> {
    match command {
        Command::Decode { id } => {
            let f = Fields::decode(id);
            println!(
                "unix_ms={} datacenter={} worker={} sequence={}",
                f.unix_ms, f.datacenter, f.worker, f.sequence
            );
        }
        Command::Generate {
            datacenter,
            worker,
            count,
        } => {
            let mut state = Fields {
                unix_ms: 0,
                datacenter,
                worker,
                sequence: 0,
            };
            for _ in 0..count {
                loop {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_err(|_| "clock before Unix epoch")?
                        .as_millis() as u64;
                    if let Some(id) = state.next(now)? {
                        println!("{id}");
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }
    Ok(())
}

fn main() {
    if let Err(message) = run(Command::parse()) {
        eprintln!("{message}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn christmas_midnight() {
        let mut f = Fields {
            unix_ms: 0,
            datacenter: 12,
            worker: 25,
            sequence: 0,
        };
        let id = f.next(1798156800000).unwrap().unwrap();
        assert_eq!(id, 2136250569325121536);
        assert_eq!(Fields::decode(id), f);
    }
    #[test]
    fn exhaustion_and_reset() {
        let mut f = Fields::decode(0);
        for id in 1..=4095 {
            assert_eq!(f.next(EPOCH), Ok(Some(id)));
        }
        assert_eq!(f.next(EPOCH), Ok(None));
        assert_eq!(f.next(EPOCH + 1), Ok(Some(1 << 22)));
        assert!(f.next(EPOCH).is_err());
    }
    #[test]
    fn limits() {
        let mut f = Fields::decode(i64::MAX as u64 - 1);
        assert_eq!(f.next(EPOCH + (1 << 41) - 1), Ok(Some(i64::MAX as u64)));
        assert!(f.next(EPOCH + (1 << 41)).is_err());
        assert!(f.next(EPOCH - 1).is_err());
    }
    #[test]
    fn invalid_arguments() {
        for flag in ["--worker", "--datacenter"] {
            assert!(Command::try_parse_from(["snowflake", "generate", flag, "32"]).is_err());
        }
        assert!(Command::try_parse_from(["snowflake", "decode", "9223372036854775808"]).is_err());
    }
}
