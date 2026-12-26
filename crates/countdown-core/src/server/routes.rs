//! The three routes and the check of HomeBase's signature.

use super::{http::Request, Config};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

const FRESH_SECONDS: u64 = 300;
const PAGE: &str = "<!doctype html>\n<html lang=\"en\"><meta charset=\"utf-8\">\
<title>Project Countdown</title><h1>Project Countdown</h1>\
<p>The timer runs in its own window. Nothing can be started or cancelled from this page.</p></html>\n";

pub struct Reply {
    pub status: u16,
    content_type: &'static str,
    body: &'static str,
    /// Bring the window to the front.
    pub open: bool,
}

impl Reply {
    pub fn status(status: u16) -> Self {
        Self::new(status, "text/plain; charset=utf-8", "")
    }

    fn new(status: u16, content_type: &'static str, body: &'static str) -> Self {
        Self {
            status,
            content_type,
            body,
            open: false,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            413 => "Content Too Large",
            431 => "Request Header Fields Too Large",
            _ => "Error",
        };
        format!(
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
             Content-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n{}",
            self.status,
            self.content_type,
            self.body.len(),
            self.body
        )
        .into_bytes()
    }
}

pub fn route(request: &Request, config: &Config, now_unix: u64) -> Reply {
    let host = format!("127.0.0.1:{}", config.port);
    if request.header("host") != Some(host.as_str()) {
        return Reply::status(403);
    }
    let get = request.method == "GET";
    match request.path.as_str() {
        "/health" if get => Reply::new(200, "text/plain; charset=utf-8", "ok\n"),
        "/" if get => Reply::new(200, "text/html; charset=utf-8", PAGE),
        "/homebase/open" => match config.token.as_deref() {
            None => Reply::status(404),
            Some(_) if request.method != "POST" => Reply::status(405),
            Some(token) if signed(request, token, now_unix) => Reply {
                open: true,
                ..Reply::new(200, "application/json", r#"{"path":"/"}"#)
            },
            Some(_) => Reply::status(401),
        },
        "/health" | "/" => Reply::status(405),
        _ => Reply::status(404),
    }
}

/// Checks `sha256=hex(HMAC(token, timestamp + "." + body))` and the timestamp's age.
fn signed(request: &Request, token: &str, now_unix: u64) -> bool {
    let (Some(timestamp), Some(signature)) = (
        request.header("x-homebase-timestamp"),
        request.header("x-homebase-signature"),
    ) else {
        return false;
    };
    let Ok(sent) = timestamp.parse::<u64>() else {
        return false;
    };
    let Some(given) = signature.strip_prefix("sha256=").and_then(decode_hex) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(token.as_bytes()) else {
        return false;
    };
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(&request.body);
    // `verify_slice` compares in constant time.
    mac.verify_slice(&given).is_ok() && now_unix.abs_diff(sent) <= FRESH_SECONDS
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{super::http, *};

    const NOW: u64 = 1_800_000_000;
    // HMAC-SHA256 of "1800000000.{}" with the key "secret".
    const SIGNATURE: &str =
        "sha256=bb7079132825ac793cea8c013c1dd24d926b9b02132245b10588d9e5c0df70d7";

    fn config(token: Option<&str>) -> Config {
        Config {
            port: 4999,
            token: token.map(Into::into),
        }
    }

    fn send(line: &str, headers: &[(&str, &str)], body: &str, config: &Config) -> Reply {
        let mut text = format!("{line} HTTP/1.1\r\n");
        for (name, value) in headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        text.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
        match http::parse(text.as_bytes()) {
            http::Parsed::Complete(request) => route(&request, config, NOW),
            other => panic!("{other:?}"),
        }
    }

    const HOST: (&str, &str) = ("Host", "127.0.0.1:4999");

    fn open(timestamp: &str, signature: &str, body: &str, token: Option<&str>) -> Reply {
        send(
            "POST /homebase/open",
            &[
                HOST,
                ("X-HomeBase-Timestamp", timestamp),
                ("X-HomeBase-Signature", signature),
            ],
            body,
            &config(token),
        )
    }

    #[test]
    fn health_and_page() {
        let config = config(None);
        assert_eq!(send("GET /health", &[HOST], "", &config).status, 200);
        let page = send("GET /", &[HOST], "", &config);
        assert_eq!(page.status, 200);
        assert!(page.body.contains("its own window"));
    }

    #[test]
    fn wrong_host_is_refused() {
        let config = config(None);
        for host in ["localhost:4999", "127.0.0.1:5000", "127.0.0.1", "evil.test"] {
            let reply = send("GET /health", &[("Host", host)], "", &config);
            assert_eq!(reply.status, 403, "{host}");
        }
        assert_eq!(send("GET /health", &[], "", &config).status, 403);
        assert_eq!(send("GET /health", &[HOST, HOST], "", &config).status, 403);
    }

    #[test]
    fn other_methods_and_paths() {
        let config = config(Some("secret"));
        for (line, status) in [
            ("POST /health", 405),
            ("HEAD /", 405),
            ("DELETE /", 405),
            ("GET /homebase/open", 405),
            ("GET /start", 404),
            ("POST /cancel", 404),
            ("GET /health?x=1", 404),
        ] {
            assert_eq!(send(line, &[HOST], "", &config).status, status, "{line}");
        }
    }

    #[test]
    fn good_signature_opens() {
        let reply = open("1800000000", SIGNATURE, "{}", Some("secret"));
        assert_eq!((reply.status, reply.open), (200, true));
        assert_eq!(reply.body, r#"{"path":"/"}"#);
    }

    #[test]
    fn bad_signatures_are_refused() {
        let wrong = format!("sha256={}", "0".repeat(64));
        for reply in [
            open("1800000000", &wrong, "{}", Some("secret")),
            open("1800000000", SIGNATURE, "{ }", Some("secret")),
            open("1800000000", SIGNATURE, "{}", Some("other")),
            open("1800000001", SIGNATURE, "{}", Some("secret")),
            open("1800000000", "sha256=zz", "{}", Some("secret")),
            open("soon", SIGNATURE, "{}", Some("secret")),
            send(
                "POST /homebase/open",
                &[HOST],
                "{}",
                &config(Some("secret")),
            ),
        ] {
            assert_eq!((reply.status, reply.open), (401, false));
        }
    }

    #[test]
    fn stale_requests_are_refused() {
        let at = |timestamp: u64| {
            let mut mac = Hmac::<Sha256>::new_from_slice(b"secret").unwrap();
            mac.update(format!("{timestamp}.{{}}").as_bytes());
            let hex: String = mac
                .finalize()
                .into_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            open(
                &timestamp.to_string(),
                &format!("sha256={hex}"),
                "{}",
                Some("secret"),
            )
            .status
        };
        assert_eq!(at(NOW - 300), 200);
        assert_eq!(at(NOW + 300), 200);
        assert_eq!(at(NOW - 301), 401);
        assert_eq!(at(NOW + 301), 401);
    }

    #[test]
    fn without_a_token_there_is_no_open_route() {
        let reply = open("1800000000", SIGNATURE, "{}", None);
        assert_eq!((reply.status, reply.open), (404, false));
    }
}
