//! The local web server HomeBase talks to. No route can touch the timer.

mod http;
mod routes;

use http::Parsed;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Longest a single connection may take from accept to reply.
const DEADLINE: Duration = Duration::from_secs(2);
const MAX_CONNECTIONS: usize = 32;

pub struct Config {
    pub port: u16,
    /// Signs HomeBase's requests. Never logged.
    pub token: Option<String>,
}

/// Binds to the loopback address only.
pub fn bind(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

/// Serves on background threads. `on_open` runs for a correctly signed open request.
pub fn serve(
    listener: TcpListener,
    config: Config,
    on_open: impl Fn() + Send + Sync + 'static,
) -> io::Result<()> {
    let shared = Arc::new((config, on_open, AtomicUsize::new(0)));
    thread::Builder::new()
        .name("http".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                };
                if shared.2.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    shared.2.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let worker = Arc::clone(&shared);
                let spawned = thread::Builder::new().spawn(move || {
                    let (config, on_open, count) = &*worker;
                    // A client that goes away early is of no interest.
                    let _ = handle(stream, config, on_open);
                    count.fetch_sub(1, Ordering::SeqCst);
                });
                if spawned.is_err() {
                    shared.2.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })
        .map(drop)
}

fn handle(mut stream: TcpStream, config: &Config, on_open: &impl Fn()) -> io::Result<()> {
    let started = Instant::now();
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let reply = loop {
        match http::parse(&buffer) {
            Parsed::Complete(request) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                break routes::route(&request, config, now);
            }
            Parsed::Invalid(status) => break routes::Reply::status(status),
            Parsed::Incomplete => {}
        }
        let Some(left) = DEADLINE
            .checked_sub(started.elapsed())
            .filter(|d| !d.is_zero())
        else {
            return Ok(());
        };
        stream.set_read_timeout(Some(left))?;
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    if reply.open {
        on_open();
    }
    stream.set_write_timeout(Some(DEADLINE))?;
    stream.write_all(&reply.to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    fn start() -> u16 {
        let listener = bind(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        serve(listener, Config { port, token: None }, || {}).unwrap();
        port
    }

    #[test]
    fn answers_health_over_tcp_while_slow_clients_hang() {
        let port = start();
        let mut slow: Vec<_> = (0..5)
            .map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap())
            .collect();
        for stream in &mut slow {
            stream.write_all(b"GET /hea").unwrap();
        }
        let request = format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        assert!(exchange(port, &request).starts_with("HTTP/1.1 200 "));
    }

    #[test]
    fn drops_a_client_after_the_deadline() {
        let port = start();
        let started = Instant::now();
        assert_eq!(exchange(port, "GET /health"), "");
        assert!(started.elapsed() < DEADLINE + Duration::from_secs(2));
    }

    #[test]
    fn a_taken_port_fails_to_bind() {
        let listener = bind(0).unwrap();
        assert!(bind(listener.local_addr().unwrap().port()).is_err());
    }
}
