//! Just enough HTTP/1.1, with fixed size limits.

pub const MAX_HEAD: usize = 8 * 1024;
pub const MAX_BODY: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// The value of a header that appears exactly once.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut matches = self
            .headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name));
        let (_, value) = matches.next()?;
        matches.next().is_none().then_some(value.as_str())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Incomplete,
    Invalid(u16),
    Complete(Request),
}

pub fn parse(bytes: &[u8]) -> Parsed {
    let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if bytes.len() > MAX_HEAD {
            Parsed::Invalid(431)
        } else {
            Parsed::Incomplete
        };
    };
    if end > MAX_HEAD {
        return Parsed::Invalid(431);
    }
    let Ok(head) = std::str::from_utf8(&bytes[..end]) else {
        return Parsed::Invalid(400);
    };
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(path), Some(version), None) =
        (first.next(), first.next(), first.next(), first.next())
    else {
        return Parsed::Invalid(400);
    };
    if !version.starts_with("HTTP/1.") {
        return Parsed::Invalid(400);
    }
    let mut headers = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Parsed::Invalid(400);
        };
        headers.push((name.to_string(), value.trim().to_string()));
    }
    let mut request = Request {
        method: method.to_string(),
        path: path.to_string(),
        headers,
        body: Vec::new(),
    };
    let has = |name: &str| {
        request
            .headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    };
    if has("transfer-encoding") {
        return Parsed::Invalid(400);
    }
    let length = if has("content-length") {
        match request.header("content-length").map(str::parse::<usize>) {
            Some(Ok(length)) => length,
            _ => return Parsed::Invalid(400),
        }
    } else {
        0
    };
    if length > MAX_BODY {
        return Parsed::Invalid(413);
    }
    match bytes[end + 4..].get(..length) {
        Some(body) => {
            request.body = body.to_vec();
            Parsed::Complete(request)
        }
        None => Parsed::Incomplete,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_whole_body() {
        let full = b"POST /x HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}";
        for cut in 0..full.len() {
            assert_eq!(parse(&full[..cut]), Parsed::Incomplete, "{cut}");
        }
        assert!(matches!(parse(full), Parsed::Complete(r) if r.body == b"{}"));
    }

    #[test]
    fn enforces_limits() {
        let big = b"POST /x HTTP/1.1\r\nContent-Length: 1025\r\n\r\n";
        assert_eq!(parse(big), Parsed::Invalid(413));
        assert_eq!(parse(&vec![b'a'; MAX_HEAD + 1]), Parsed::Invalid(431));
        for bad in [
            &b"GET /\r\n\r\n"[..],
            b"GET / HTTP/1.1\r\nbroken\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\nx",
            b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
        ] {
            assert_eq!(parse(bad), Parsed::Invalid(400));
        }
    }
}
