use std::sync::Arc;
use std::time::Instant;

use dotenv::dotenv;
use env_logger::Env;
use kv_protocol::MAX_MESSAGE_SIZE;
use log::{error, info};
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

#[derive(Default)]
struct ConnectionStats {
    requests_sent: u64,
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

    let mut total_sent = 0u64;

    for (id, handle) in handles.into_iter().enumerate() {
        match handle.await {
            Ok(Ok(stats)) => total_sent += stats.requests_sent,
            Ok(Err(e)) => error!("Connection {id} failed: {e}"),
            Err(e) => error!("Connection {id} task panicked: {e}"),
        }
    }

    info!(
        "Finished: {} request(s) sent across {} connection(s) in {:.2?}",
        total_sent,
        config.connections,
        start.elapsed()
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
    let mut stats = ConnectionStats::default();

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

        let command = match command {
            CommandKind::Get => format!("GET key{key}\n"),
            CommandKind::Set => format!("SET key{key} value{key}\n"),
            CommandKind::Delete => format!("DELETE key{key}\n"),
        };
        // Write directly — no channel needed
        wr.write_all(command.as_bytes()).await?;
        wr.flush().await?;

        // Read the response
        match lines.next().await {
            Some(Ok(line)) => println!("Received: {}", line),
            Some(Err(e)) => {
                error!("Connection {id} error: {}", e);
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e));
            }
            None => break,
        };

        stats.requests_sent += 1;
    }

    Ok(stats)
}
