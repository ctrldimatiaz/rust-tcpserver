use std::path::Path;
use std::time::Instant;
use std::{sync::Arc, time::Duration};

use dotenv::dotenv;
use env_logger::Env;
use hdrhistogram::Histogram;
use kv_protocol::MAX_MESSAGE_SIZE;
use log::{debug, error, info};
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

mod config;
mod rng;

use config::{Config, RunMode};
use rng::{CommandKind, SimpleRng, WeightedCommands};
use tokio_stream::StreamExt;
use tokio_util::codec::{FramedRead, LinesCodec};

// Size of the synthetic keyspace requests are drawn from, so GET/DELETE have a
// reasonable chance of hitting keys a SET already wrote.
const KEY_SPACE: u32 = 1000;

fn new_hist() -> Histogram<u64> {
    Histogram::new_with_bounds(1, 60_000_000, 3).unwrap() // 1 µs .. 60 s
}

struct ConnectionStats {
    requests_sent: u64,
    pub errors: u64,
    pub latency: [Histogram<u64>; 3], // indexed by CommandKind as usize
}

impl ConnectionStats {
    fn new() -> Self {
        Self {
            requests_sent: 0,
            errors: 0,
            latency: std::array::from_fn(|_| new_hist()),
        }
    }
}

#[tokio::main]
async fn main() {
    // load .env
    dotenv().ok();

    let env = Env::default().filter_or("RUST_LOG", "info");

    env_logger::init_from_env(env);

    let config = Arc::new(Config::from_args());
    let weighted = Arc::new(WeightedCommands::new(config.commands.clone()));

    match config.run_mode {
        RunMode::Requests(n) => info!(
            "Starting load run: {} connection(s) x {} request(s) each against {}:{}",
            config.connections, n, config.ip, config.port
        ),
        RunMode::Duration(d) => info!(
            "Starting load run: {} connection(s) against {}:{} for {:?}",
            config.connections, config.ip, config.port, d
        ),
    }

    let deadline = match config.run_mode {
        RunMode::Duration(duration) => Some(Instant::now() + duration),
        RunMode::Requests(_) => None,
    };

    let start = Instant::now();
    let mut handles = Vec::with_capacity(config.connections);

    for id in 0..config.connections {
        let config = Arc::clone(&config);
        let weighted = Arc::clone(&weighted);

        handles.push(tokio::spawn(async move {
            run_connection(id, config, weighted, deadline).await
        }));
    }

    let mut total: [Histogram<u64>; 3] = std::array::from_fn(|_| new_hist());
    let mut total_sent = 0u64;
    let mut errors = 0;

    for (id, handle) in handles.into_iter().enumerate() {
        match handle.await {
            Ok(Ok(stats)) => {
                total_sent += stats.requests_sent;
                errors = stats.errors;
                for (t, h) in total.iter_mut().zip(&stats.latency) {
                    t.add(h).unwrap();
                }
            }
            Ok(Err(e)) => {
                errors += 1;
                error!("Connection {id} failed: {e}")
            }
            Err(e) => {
                errors += 1;
                error!("Connection {id} task panicked: {e}")
            }
        }
    }

    let mut contents = format!(
        "{:<8}{:>10}{:>12}{:>10}{:>10}{:>10}{:>10}\n",
        "op", "count", "ops/s", "p50 µs", "p99 µs", "p99.9 µs", "max µs",
    );

    store_benchmarks(start, total, config.benchmark_path.clone(), &mut contents).await;

    info!(
        "Finished: {} request(s) sent across {} connection(s) in {:.2?} | {} request(s) with error",
        total_sent,
        config.connections,
        start.elapsed(),
        errors,
    );
}

// Opens one persistent connection and keeps sending requests over it, according to the
// configured command weights, until this connection's own request count or the shared
// deadline is reached. `--requests` is a per-connection count, so `--connections 100
// --requests 50` sends 50 requests on each of the 100 connections (5000 total), not 50
// requests shared across all of them.
async fn run_connection(
    id: usize,
    config: Arc<Config>,
    weighted: Arc<WeightedCommands>,
    deadline: Option<Instant>,
) -> Result<ConnectionStats, std::io::Error> {
    let stream = TcpStream::connect(format!("{}:{}", config.ip, config.port)).await?;
    let (rd, mut wr) = stream.into_split();
    let mut lines = FramedRead::new(rd, LinesCodec::new_with_max_length(MAX_MESSAGE_SIZE));

    let mut rng = SimpleRng::seeded(id as u64);
    let mut stats = ConnectionStats::new();

    let warmup_end = Instant::now() + config.warmup;

    loop {
        //choose between requests or duration mode
        match config.run_mode {
            RunMode::Requests(target) => {
                if stats.requests_sent >= target {
                    break;
                }
            }
            RunMode::Duration(_) => {
                if Instant::now() >= deadline.expect("duration run mode always has a deadline") {
                    break;
                }
            }
        }

        let command = weighted.pick(&mut rng);
        let key = rng.gen_range(KEY_SPACE);

        let raw_command = match command {
            CommandKind::Get => format!("GET key{key}\n"),
            CommandKind::Set => format!("SET key{key} value{key}\n"),
            CommandKind::Delete => format!("DELETE key{key}\n"),
        };
        // Write directly — no channel needed
        let t0 = Instant::now();

        wr.write_all(raw_command.as_bytes()).await?;
        wr.flush().await?;

        // Read the response
        match lines.next().await {
            Some(Ok(line)) => debug!("Received: {}", line),
            Some(Err(e)) => {
                error!("Connection {id} error: {}", e);
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e));
            }
            None => break,
        };

        if config.warmup > Duration::from_secs(0) && t0 >= warmup_end {
            // NEW: skip warmup samples
            let us = t0.elapsed().as_micros().max(1) as u64;
            stats.latency[command as usize].saturating_record(us);
        }

        stats.requests_sent += 1;
    }

    Ok(stats)
}

// Function that will store the benchmarks in file specified in environment variable
// Receives the start instant, total histogram per benchmark, benchmark file path and contents to be
// stored from all benched connections per client run (we could have multiple connection)
pub async fn store_benchmarks(
    start: Instant,
    total: [Histogram<u64>; 3],
    benchmark_path: String,
    contents: &mut String,
) {
    let secs = start.elapsed().as_secs_f64();

    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&benchmark_path)
        .await
        .unwrap();

    for (name, h) in ["GET", "SET", "DELETE"].iter().zip(&total) {
        if h.is_empty() {
            continue;
        }

        contents.push_str(
            format!(
                "{:<8}{:>10}{:>12.0}{:>10}{:>10}{:>10}{:>10}\n",
                name,
                h.len(),
                h.len() as f64 / secs,
                h.value_at_quantile(0.50),
                h.value_at_quantile(0.99),
                h.value_at_quantile(0.999),
                h.max()
            )
            .as_str(),
        );
    }

    file.write_all(contents.as_bytes()).await.unwrap()
}
