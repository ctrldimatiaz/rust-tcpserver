use std::fmt;
use std::sync::Arc;

use kv_protocol::{MAX_MESSAGE_SIZE, parse_command};
use log::{debug, error};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::{Mutex, mpsc};
use tokio_stream::StreamExt;
use tokio_util::codec::{FramedRead, LinesCodec};

use crate::storage::store::Store;

#[derive(Debug)]
pub enum HandlerError {
    InvalidCommand,
}

impl fmt::Display for HandlerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCommand => write!(f, "Invalid command"),
        }
    }
}

impl std::error::Error for HandlerError {}

pub struct ConnectionHandler {
    store: Arc<Mutex<Store>>,
}

impl ConnectionHandler {
    // New handler with shared Store reference
    pub fn new(store: Arc<Mutex<Store>>) -> Self {
        Self { store }
    }

    // Responsible for reading, parsing and processing commands for the lifetime of the
    // connection: keeps the socket open across multiple commands until the client closes
    // it or an I/O error occurs, instead of stopping after the first one.
    pub async fn handle(&self, socket: TcpStream) -> Result<(), HandlerError> {
        let (rd, mut wr) = socket.into_split();
        let mut lines = FramedRead::new(rd, LinesCodec::new_with_max_length(MAX_MESSAGE_SIZE));

        // Channel: spawned tasks send responses here
        let (tx, mut rx) = mpsc::channel::<String>(32);

        // Dedicated writer — the ONLY owner of `wr`
        let writer = tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                if let Err(e) = wr.write_all(msg.as_bytes()).await {
                    error!("Write error: {}", e);
                    break;
                }
            }
        });

        loop {
            let line = match lines.next().await {
                Some(Ok(line)) => {
                    debug!("Received {}", line);
                    line
                }
                Some(Err(e)) => {
                    error!("Read error: {}", e);
                    return Err(HandlerError::InvalidCommand);
                }
                None => break,
            };

            let command = match parse_command(line.as_str()) {
                Ok(c) => c,
                Err(e) => {
                    error!("Command parser error: {}", e);

                    let msg = format!("{}\n", e);
                    let _ = tx.send(msg).await;
                    continue;
                }
            };

            let store = self.store.clone();
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut s = store.lock().await;
                let response = s.execute(command).await;
                let _ = tx.send(format!("{}\n", response.as_string())).await;
            });
        }

        drop(tx); // signal writer to shut down
        writer.await.ok();
        Ok(())
    }
}
