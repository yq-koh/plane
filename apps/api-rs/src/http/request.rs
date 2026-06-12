//! HTTP request parsing.

use std::collections::HashMap;
use std::io::{self, BufRead};

use crate::util::percent_decode;

/// A parsed HTTP request.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    /// Request path with the trailing/leading slashes preserved, query removed.
    pub path: String,
    /// Decoded query-string parameters.
    pub query: HashMap<String, String>,
    /// Header names are lowercased for case-insensitive lookup.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    /// Path parameters populated by the router after a route match.
    pub params: HashMap<String, String>,
}

impl Request {
    /// Read and parse a single request from a buffered reader.
    ///
    /// Returns `Ok(None)` on a clean EOF before any bytes are read (the peer
    /// closed a keep-alive connection), and an error for malformed input.
    pub fn parse<R: BufRead>(reader: &mut R) -> io::Result<Option<Request>> {
        let mut request_line = String::new();
        let n = reader.read_line(&mut request_line)?;
        if n == 0 {
            return Ok(None);
        }

        let request_line = request_line.trim_end();
        let mut parts = request_line.split_whitespace();
        let method = parts
            .next()
            .ok_or_else(|| bad("missing method"))?
            .to_string();
        let target = parts
            .next()
            .ok_or_else(|| bad("missing request target"))?
            .to_string();

        let (path, query) = split_target(&target);

        let mut headers = HashMap::new();
        loop {
            let mut line = String::new();
            let read = reader.read_line(&mut line)?;
            if read == 0 {
                break;
            }
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
            }
        }

        let body = match headers.get("content-length") {
            Some(len) => {
                let len: usize = len.parse().map_err(|_| bad("invalid content-length"))?;
                let mut buf = vec![0u8; len];
                reader.read_exact(&mut buf)?;
                buf
            }
            None => Vec::new(),
        };

        Ok(Some(Request {
            method,
            path,
            query,
            headers,
            body,
            params: HashMap::new(),
        }))
    }

    /// Case-insensitive header lookup.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(|s| s.as_str())
    }

    /// A required path parameter captured by the router.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.get(name).map(|s| s.as_str())
    }

    /// A query-string parameter.
    pub fn query(&self, name: &str) -> Option<&str> {
        self.query.get(name).map(|s| s.as_str())
    }

    /// Parse the body as JSON, returning `None` on an empty or invalid body.
    pub fn json(&self) -> Option<serde_json::Value> {
        if self.body.is_empty() {
            return Some(serde_json::Value::Object(Default::default()));
        }
        serde_json::from_slice(&self.body).ok()
    }
}

fn split_target(target: &str) -> (String, HashMap<String, String>) {
    let mut query = HashMap::new();
    let (path, raw_query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q),
        None => (target.to_string(), ""),
    };
    for pair in raw_query.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        query.insert(percent_decode(k), percent_decode(v));
    }
    (path, query)
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn parse(raw: &str) -> Request {
        let mut reader = BufReader::new(raw.as_bytes());
        Request::parse(&mut reader).unwrap().unwrap()
    }

    #[test]
    fn parses_method_path_and_query() {
        let req =
            parse("GET /api/v1/states/?per_page=50&fields=id%2Cname HTTP/1.1\r\nHost: x\r\n\r\n");
        assert_eq!(req.method, "GET");
        assert_eq!(req.path, "/api/v1/states/");
        assert_eq!(req.query("per_page"), Some("50"));
        assert_eq!(req.query("fields"), Some("id,name"));
        assert_eq!(req.header("host"), Some("x"));
    }

    #[test]
    fn reads_body_using_content_length() {
        let body = r#"{"name":"Backlog"}"#;
        let raw = format!(
            "POST /x HTTP/1.1\r\nContent-Length: {}\r\nX-Api-Key: k\r\n\r\n{}",
            body.len(),
            body
        );
        let req = parse(&raw);
        assert_eq!(req.method, "POST");
        assert_eq!(req.header("x-api-key"), Some("k"));
        assert_eq!(req.json().unwrap()["name"], "Backlog");
    }

    #[test]
    fn clean_eof_returns_none() {
        let mut reader = BufReader::new(&b""[..]);
        assert!(Request::parse(&mut reader).unwrap().is_none());
    }
}
