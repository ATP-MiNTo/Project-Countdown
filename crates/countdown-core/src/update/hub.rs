//! The one request to HomeBase: stop this program and run its install.
//! The token, the address and the body are never logged.

use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

pub const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_STATUS_LINE: usize = 256;

/// The port of `HOMEBASE_HUB_URL`, which must be HomeBase on the loopback address.
pub fn port(url: &str) -> Option<u16> {
    let rest = url.strip_prefix("http://127.0.0.1:")?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let port = rest.strip_suffix("/hub/v1")?;
    if !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    port.parse().ok().filter(|&p| p > 0)
}

/// True only for 202. The caller has checked the version and the token.
pub fn request_install(port: u16, token: &str, version: &str) -> bool {
    matches!(post(port, token, version, TIMEOUT), Ok(202))
}

fn post(port: u16, token: &str, version: &str, timeout: Duration) -> io::Result<u16> {
    let deadline = Instant::now() + timeout;
    let left = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, left()?)?;
    let body = format!(r#"{{"version":"{version}"}}"#);
    let request = format!(
        "POST /hub/v1/self/update HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Authorization: Bearer {token}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.set_write_timeout(Some(left()?))?;
    stream.write_all(request.as_bytes())?;

    let mut reply = Vec::new();
    let mut chunk = [0u8; 64];
    while !reply.contains(&b'\n') && reply.len() < MAX_STATUS_LINE {
        stream.set_read_timeout(Some(left()?))?;
        match stream.read(&mut chunk)? {
            0 => break,
            n => reply.extend_from_slice(&chunk[..n]),
        }
    }
    status(&reply).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn status(reply: &[u8]) -> Option<u16> {
    let line = reply.split(|&b| b == b'\n').next()?;
    let mut words = std::str::from_utf8(line).ok()?.split_ascii_whitespace();
    if !words.next()?.starts_with("HTTP/1.") {
        return None;
    }
    words.next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    #[test]
    fn only_the_loopback_hub_address() {
        assert_eq!(port("http://127.0.0.1:4300/hub/v1"), Some(4300));
        assert_eq!(port("http://127.0.0.1:4300/hub/v1/"), Some(4300));
        for bad in [
            "",
            "https://127.0.0.1:4300/hub/v1",
            "http://localhost:4300/hub/v1",
            "http://127.0.0.1/hub/v1",
            "http://127.0.0.1:0/hub/v1",
            "http://127.0.0.1:70000/hub/v1",
            "http://127.0.0.1:+80/hub/v1",
            "http://127.0.0.1:80@evil.test/hub/v1",
            "http://127.0.0.1:4300/hub/v1//",
            "http://127.0.0.1:4300/hub/v2",
            "http://127.0.0.1:4300/hub/v1?x",
        ] {
            assert_eq!(port(bad), None, "{bad}");
        }
    }

    /// Answers one request and returns what was asked.
    fn hub(reply: &'static str) -> (u16, thread::JoinHandle<String>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 256];
            while !request.ends_with(b"\"}") {
                let n = stream.read(&mut chunk).unwrap();
                assert!(n > 0, "the request ended early");
                request.extend_from_slice(&chunk[..n]);
            }
            stream.write_all(reply.as_bytes()).unwrap();
            String::from_utf8(request).unwrap()
        });
        (port, served)
    }

    #[test]
    fn sends_exactly_the_request() {
        let (port, served) = hub("HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n");
        assert!(request_install(port, "secret", "1.2.3"));
        assert_eq!(
            served.join().unwrap(),
            format!(
                "POST /hub/v1/self/update HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
                 Authorization: Bearer secret\r\nContent-Type: application/json\r\n\
                 Content-Length: 19\r\nConnection: close\r\n\r\n{{\"version\":\"1.2.3\"}}"
            )
        );
    }

    #[test]
    fn anything_but_202_is_not_now() {
        for reply in [
            "HTTP/1.1 200 OK\r\n\r\n",
            "HTTP/1.1 403 Forbidden\r\n\r\n",
            "HTTP/1.1 409 Conflict\r\n\r\n",
            "HTTP/1.1 429 Too Many Requests\r\n\r\n",
            "202\r\n",
            "",
        ] {
            let (port, served) = hub(reply);
            assert!(!request_install(port, "t", "1.2.3"), "{reply:?}");
            served.join().unwrap();
        }
    }

    #[test]
    fn a_silent_or_absent_hub_times_out() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let started = Instant::now();
        assert!(post(port, "t", "1", Duration::from_millis(200)).is_err());
        assert!(started.elapsed() < Duration::from_secs(3));
        drop(listener);
        assert!(!request_install(port, "t", "1"));
    }
}
