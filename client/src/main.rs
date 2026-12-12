use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use dotenv::dotenv;
use env_logger::Env;
use hdrhistogram::Histogram;
use kv_protocol::MAX_MESSAGE_SIZE;
use log::{debug, error, info, warn};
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

const OP_NAMES: [&str; 3] = ["GET", "SET", "DELETE"];

const CSV_HEADER: &str = "timestamp_unix,client_build,connections,mode,warmup_s,\
command_mix,op,count,ops_s,p50_us,p99_us,p999_us,max_us,measured_s,failed_connections";

fn new_hist() -> Histogram<u64> {
    Histogram::new_with_bounds(1, 60_000_000, 3).unwrap() // 1 µs .. 60 s
}

struct ConnectionStats {
    measured: u64,
    warmup: u64,
    pub latency: [Histogram<u64>; 3], // indexed by CommandKind as usize
}

impl ConnectionStats {
    fn new() -> Self {
        Self {
            measured: 0,
            warmup: 0,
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
    let measure_from = start + config.warmup;
    let mut handles = Vec::with_capacity(config.connections);

    for id in 0..config.connections {
        let config = Arc::clone(&config);
        let weighted = Arc::clone(&weighted);

        handles.push(tokio::spawn(async move {
            run_connection(id, config, weighted, measure_from, deadline).await
        }));
    }

    let mut total: [Histogram<u64>; 3] = std::array::from_fn(|_| new_hist());
    let mut measured = 0u64;
    let mut warmup_reqs = 0u64;
    let mut failed = 0usize;

    for (id, handle) in handles.into_iter().enumerate() {
        match handle.await {
            Ok(Ok(stats)) => {
                measured += stats.measured;
                warmup_reqs += stats.warmup;
                for (t, h) in total.iter_mut().zip(&stats.latency) {
                    t.add(h).unwrap();
                }
            }
            Ok(Err(e)) => {
                failed += 1;
                error!("Connection {id} failed: {e}");
            }
            Err(e) => {
                failed += 1;
                error!("Connection {id} task panicked: {e}");
            }
        }
    }

    // Only the time AFTER the warmup counts, matching what the histograms contain.
    let secs = Instant::now()
        .saturating_duration_since(measure_from)
        .as_secs_f64();

    let rows = build_rows(&total, secs);

    if let Err(e) = append_csv(&config, &rows, secs, failed) {
        error!(
            "Could not write benchmark results to {}: {e}",
            config.benchmark_path
        );
    }

    info!(
        "Finished: {measured} measured + {warmup_reqs} warmup request(s) across {} connection(s) \
         | measured window {secs:.2}s | {failed} failed connection(s)",
        config.connections,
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
    measure_from: Instant,
    deadline: Option<Instant>,
) -> Result<ConnectionStats, std::io::Error> {
    let stream = TcpStream::connect(format!("{}:{}", config.ip, config.port)).await?;
    let (rd, mut wr) = stream.into_split();
    let mut lines = FramedRead::new(rd, LinesCodec::new_with_max_length(MAX_MESSAGE_SIZE));

    let mut rng = SimpleRng::seeded(id as u64);
    let mut stats = ConnectionStats::new();

    loop {
        let done = match config.run_mode {
            RunMode::Requests(target) => stats.measured >= target,
            RunMode::Duration(_) => {
                Instant::now() >= deadline.expect("duration run mode always has a deadline")
            }
        };
        if done {
            break;
        }

        let command = weighted.pick(&mut rng);
        let key = rng.gen_range(KEY_SPACE);

        let raw_command = match command {
            CommandKind::Get => format!("GET key{key}\n"),
            CommandKind::Set => format!("SET key{key} value{key}\n"),
            CommandKind::Delete => format!("DELETE key{key}\n"),
        };

        let t0 = Instant::now();
        wr.write_all(raw_command.as_bytes()).await?;
        let reply = lines.next().await;
        let elapsed = t0.elapsed(); // taken before any logging, so logging is not measured

        match reply {
            Some(Ok(line)) => debug!("Received: {line}"),
            Some(Err(e)) => {
                error!("Connection {id} error: {e}");
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e));
            }
            None => {
                warn!("Connection {id}: server closed the connection");
                break;
            }
        }

        if t0 >= measure_from {
            let us = elapsed.as_micros().max(1) as u64;
            stats.latency[command as usize].saturating_record(us);
            stats.measured += 1;
        } else {
            stats.warmup += 1;
        }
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

fn make_row(op: &'static str, h: &Histogram<u64>, secs: f64) -> Row {
    Row {
        op,
        count: h.len(),
        ops_s: if secs > 0.0 {
            h.len() as f64 / secs
        } else {
            0.0
        },
        p50: h.value_at_quantile(0.50),
        p99: h.value_at_quantile(0.99),
        p999: h.value_at_quantile(0.999),
        max: h.max(),
    }
}

// One row per operation that was used, plus an "ALL" row with every request combined.
fn build_rows(total: &[Histogram<u64>; 3], secs: f64) -> Vec<Row> {
    let mut all = new_hist();
    let mut rows = Vec::new();

    for (name, h) in OP_NAMES.iter().zip(total) {
        if h.is_empty() {
            continue;
        }
        all.add(h).unwrap();
        rows.push(make_row(name, h, secs));
    }
    if !all.is_empty() {
        rows.push(make_row("ALL", &all, secs));
    }
    rows
}
fn append_csv(config: &Config, rows: &[Row], secs: f64, failed: usize) -> std::io::Result<()> {
    let path = &config.benchmark_path;
    let needs_header = std::fs::metadata(path)
        .map(|m| m.len() == 0)
        .unwrap_or(true);

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mode = mode_label(config);
    let build = build_label();

    let mut out = String::new();
    if needs_header {
        out.push_str(CSV_HEADER);
        out.push('\n');
    }
    for r in rows {
        out.push_str(&format!(
            "{timestamp},{build}, {},{mode},{},\"{}\",{},{},{:.1},{},{},{},{},{secs:.3},{failed}\n",
            config.connections,
            config.warmup.as_secs_f64(),
            config.command_mix,
            r.op,
            r.count,
            r.ops_s,
            r.p50,
            r.p99,
            r.p999,
            r.max
        ));
    }

    // One write per run, so rows from the same run stay together.
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(out.as_bytes())
}

fn mode_label(config: &Config) -> String {
    match config.run_mode {
        RunMode::Requests(n) => format!("requests={n}"),
        RunMode::Duration(d) => format!("duration={}s", d.as_secs_f64()),
    }
}

fn build_label() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}
struct Row {
    op: &'static str,
    count: u64,
    ops_s: f64,
    p50: u64,
    p99: u64,
    p999: u64,
    max: u64,
}
