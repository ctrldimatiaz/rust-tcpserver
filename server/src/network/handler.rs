use std::fmt;
use std::sync::Arc;

use kv_protocol::parse_command;
use log::{error, info};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::Mutex;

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
    pub async fn handle(&self, mut socket: TcpStream) -> Result<(), HandlerError> {
        let mut buf_reader = BufReader::new(&mut socket);

        loop {
            let mut message = String::new();

            let bytes_read = match buf_reader.read_line(&mut message).await {
                Ok(n) => n,
                Err(e) => {
                    error!("Got error reading from socket: {}", e);
                    return Err(HandlerError::InvalidCommand);
                }
            };

            // Client closed the connection
            if bytes_read == 0 {
                return Ok(());
            }

            let command = match parse_command(message.as_str()) {
                Ok(c) => c,
                Err(e) => {
                    let error_message = format!("Got error parsing command: {}", e);

                    error!("{error_message}");

                    // Terminated with `\n`: the client reads responses with `read_line`.
                    if let Err(ew) = buf_reader
                        .write_all(format!("{error_message}\n").as_bytes())
                        .await
                    {
                        error!("Got error writing back the result: {}", ew);
                        return Err(HandlerError::InvalidCommand);
                    }

                    continue;
                }
            };

            info!("Read result {}", message);

            // Process the command and store it
            let mut store = self.store.lock().await;

            let response = store.execute(command).await;

            if let Err(e) = buf_reader.write_all(&response.as_bytes()).await {
                error!("Got error writing back the result: {}", e);
                return Err(HandlerError::InvalidCommand);
            }
        }
    }
}
