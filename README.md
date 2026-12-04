# Key-Value TCP Server and Client

## Description 

The purpose of the TCP Server is to perform key-value pairs storage while processing multiple connections commands. More specifically we will have SET, GET and DELETE commands.

## Architecture

A Cargo workspace containing an async TCP server implementing a Redis-like key-value protocol, the client to connect to the server and the common protocol used structures.

`/client` - Here will sit the client responsible for openning connection and sending the requested commands.

`/server` - Here will sit the server responsible for listening in an address, receiving the commands and processing it. <br/>
&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;`/server/network/listener` - Responsible for listening, accepting connections.<br/>
&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;`/server/network/handler` - Responsible for processing each command message.<br/>
&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;`/server/storage/store` - Responsible for data storage through any available command with get, set and delete methods. 

`/protocol` - Lib responsible for having the commons enums and functions shared across the protocol between client and server. 
&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;`/protocol/src/command` - Command and response enums.<br/>
&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;`/protocol/src/errors` - Parsing errors enum.<br/>
&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;`/protocol/src/parser` - Here sits the function that parses the commands.

## Installation

Make sure you have Rust Compiler and Cargo installed. Once installed, you may run the project with --package argument like:

```shell
cargo run -p {package}
```
You should have the server running before running the client as follows: 

```shell
cargo run -p server
cargo run -p client
```

## Client usage

The client is configured via CLI flags (not environment variables), so it can be
driven as a one-off command or a load-generation run:

```shell
cargo run -p client -- --connections 100 --requests 50 --command-mix "get:60;set:40"
```

`--requests` is a **per-connection** count: the example above opens 100 connections
and sends 50 requests on *each* one (5000 total), not 50 requests shared across all
of them.

| Flag               | Default       | Description                                                        |
|--------------------|---------------|----------------------------------------------------------------------|
| `--ip`              | `127.0.0.1`   | Server IP to connect to                                              |
| `--port`            | `6379`        | Server port to connect to                                            |
| `--connections`     | `1`           | Number of concurrent connections                                     |
| `--requests`        | `1`           | Requests to send per connection (mutually exclusive with `--duration-secs`) |
| `--duration-secs`   | unset         | Run each connection for this many seconds instead of a fixed request count |
| `--warmup`          | `2`           | Warmup of benchamrk in seconds to get requests under load                         |
| `--command-mix`     | `get:100`     | Weighted command mix, e.g. `"get:60;set:40"`                         |

Run `cargo run -p client -- --help` for the same reference on the command line.

## Environment variables

`RUST_LOG`<br/>
`IP`<br/>
`PORT`
`STORAGE`
`BENCHMARK_PATH`
`RUST_LOG` defaults to info.<br/>

Available log levels include:<br/>

error (Level 1)<br/>
warn (Level 2)<br/>
info (Level 3)<br/>
debug (Level 4)<br/>
trace (Level 5)

`IP` used by the server (the client takes `--ip` as a CLI flag instead)<br/>
`PORT` used by the server (the client takes `--port` as a CLI flag instead)
`STORAGE` json file to store the data
`BENCHMARK_PATH` benchmark file path to be saved when client is running the benchmarks
