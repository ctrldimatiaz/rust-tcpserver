use std::{env, str::FromStr, time::Duration};

use crate::rng::CommandKind;

#[derive(Debug, Clone, Copy)]
pub enum RunMode {
    // Send this many requests on *each* connection, then stop that connection.
    Requests(u64),
    // Keep sending requests on each connection until this much time has elapsed.
    Duration(Duration),
}

pub struct Config {
    pub ip: String,
    pub port: u16,
    pub connections: usize,
    pub run_mode: RunMode,
    pub commands: Vec<(CommandKind, u32)>,
    pub warmup: Duration,
    pub benchmark_path: String,
    pub command_mix: String,
}

impl Config {
    // Builds the load-run configuration from CLI arguments, e.g.:
    //   client --connections 100 --requests 50 --command-mix "get:60;set:40"
    // Every flag has a default matching the previous single-request manual-usage
    // behavior (1 connection, 1 request, GET only, against 127.0.0.1:6379).
    pub fn from_args() -> Self {
        Self::parse(env::args().skip(1))
    }

    fn parse(args: impl Iterator<Item = String>) -> Self {
        let mut ip = env::var("IP").unwrap();
        let mut port: u16 = env::var("PORT").unwrap().parse().unwrap();
        let mut connections: usize = 1;
        let mut requests: Option<u64> = None;
        let mut duration_secs: Option<u64> = None;
        let mut command_mix = "get:100".to_string();
        let mut warmup = Duration::from_secs(0);

        let benchmark_path = env::var("BENCHMARK_FILE_PATH").unwrap();

        let mut args = args;

        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--ip" => ip = next_value(&flag, &mut args),
                "--port" => port = parse_value(&flag, next_value(&flag, &mut args)),
                "--connections" => connections = parse_value(&flag, next_value(&flag, &mut args)),
                "--requests" => requests = Some(parse_value(&flag, next_value(&flag, &mut args))),
                "--duration-secs" => {
                    duration_secs = Some(parse_value(&flag, next_value(&flag, &mut args)))
                }
                "--command-mix" => command_mix = next_value(&flag, &mut args),
                "--warmup" => {
                    warmup = Duration::from_secs(parse_value(&flag, next_value(&flag, &mut args)))
                }
                "-h" | "--help" => {
                    print_help();
                    std::process::exit(0);
                }
                other => panic!("Unknown argument '{other}' (use --help for usage)"),
            }
        }

        assert!(connections > 0, "--connections must be at least 1");

        let run_mode = match (requests, duration_secs) {
            (Some(_), Some(_)) => {
                panic!("Set only one of --requests or --duration-secs, not both")
            }
            (Some(r), None) => RunMode::Requests(r),
            (None, Some(d)) => RunMode::Duration(Duration::from_secs(d)),
            (None, None) => RunMode::Requests(1),
        };

        let commands = parse_commands(&command_mix);

        Self {
            ip,
            port,
            connections,
            run_mode,
            commands,
            warmup,
            benchmark_path,
            command_mix,
        }
    }
}

// Pops the next argument as a flag's value, panicking with a helpful message if the
// flag was the last argument on the command line.
fn next_value(flag: &str, args: &mut impl Iterator<Item = String>) -> String {
    args.next()
        .unwrap_or_else(|| panic!("{flag} requires a value"))
}

fn parse_value<T: FromStr>(flag: &str, value: String) -> T {
    value
        .parse()
        .unwrap_or_else(|_| panic!("Invalid value '{value}' for {flag}"))
}

fn print_help() {
    println!(
        "Usage: client [OPTIONS]\n\
         \n\
         Options:\n\
         \x20\x20--ip <IP>              Server IP to connect to [default: 127.0.0.1]\n\
         \x20\x20--port <PORT>          Server port to connect to [default: 6379]\n\
         \x20\x20--connections <N>      Number of concurrent connections [default: 1]\n\
         \x20\x20--requests <N>         Requests to send *per connection* [default: 1]\n\
         \x20\x20--duration-secs <N>    Run each connection for this many seconds instead of a fixed request count\n\
         \x20\x20--command-mix <SPEC>   Weighted command mix, e.g. \"get:60;set:40\" [default: get:100]\n\
         \x20\x20-h, --help             Print this help message\n\
         \n\
         Example:\n\
         \x20\x20client --connections 100 --requests 50 --command-mix \"get:60;set:40\""
    );
}

// Parses a "name:weight;name:weight" spec (e.g. "get:70;set:30") into weighted
// command entries. Recognized names are get, set and del/delete (case-insensitive).
fn parse_commands(spec: &str) -> Vec<(CommandKind, u32)> {
    let entries: Vec<(CommandKind, u32)> = spec
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let mut parts = entry.split(':');

            let name = parts
                .next()
                .unwrap_or_else(|| panic!("Invalid --command-mix entry '{entry}'"));

            let weight = parts.next().unwrap_or_else(|| {
                panic!("--command-mix entry '{entry}' is missing a weight (expected name:weight)")
            });

            let kind = match name.trim().to_lowercase().as_str() {
                "get" => CommandKind::Get,
                "set" => CommandKind::Set,
                "del" | "delete" => CommandKind::Delete,
                other => panic!("Unknown command '{other}' in --command-mix"),
            };

            let weight: u32 = weight
                .trim()
                .parse()
                .unwrap_or_else(|_| panic!("Invalid weight '{weight}' in --command-mix"));

            (kind, weight)
        })
        .collect();

    assert!(
        !entries.is_empty() && entries.iter().map(|(_, weight)| weight).sum::<u32>() > 0,
        "--command-mix must specify at least one command with a positive weight"
    );

    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(spec: &[&str]) -> impl Iterator<Item = String> {
        spec.iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn defaults_to_one_connection_and_one_request() {
        let config = Config::parse(args(&[]));

        assert_eq!(config.connections, 1);
        assert!(matches!(config.run_mode, RunMode::Requests(1)));
        assert_eq!(config.ip, "127.0.0.1");
        assert_eq!(config.port, 6379);
        assert_eq!(config.commands, vec![(CommandKind::Get, 100)]);
    }

    #[test]
    fn requests_is_per_connection_not_a_shared_total() {
        let config = Config::parse(args(&[
            "--connections",
            "100",
            "--requests",
            "50",
            "--command-mix",
            "get:60;set:40",
        ]));

        assert_eq!(config.connections, 100);
        assert!(matches!(config.run_mode, RunMode::Requests(50)));
        assert_eq!(
            config.commands,
            vec![(CommandKind::Get, 60), (CommandKind::Set, 40)]
        );
    }

    #[test]
    fn duration_secs_sets_duration_run_mode() {
        let config = Config::parse(args(&["--duration-secs", "30"]));

        assert!(matches!(config.run_mode, RunMode::Duration(d) if d == Duration::from_secs(30)));
    }

    #[test]
    #[should_panic(expected = "Set only one of --requests or --duration-secs")]
    fn rejects_requests_and_duration_together() {
        Config::parse(args(&["--requests", "10", "--duration-secs", "10"]));
    }

    #[test]
    #[should_panic(expected = "--connections must be at least 1")]
    fn rejects_zero_connections() {
        Config::parse(args(&["--connections", "0"]));
    }
}
