//! HTTP response construction and serialization.

use std::io::{self, Write};

/// An HTTP response with a status code, headers, and a byte body.
#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16) -> Response {
        Response {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Build a JSON response from any serializable value.
    pub fn json<T: serde::Serialize>(status: u16, value: &T) -> Response {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        let mut res = Response::new(status);
        res.headers
            .push(("Content-Type".into(), "application/json".into()));
        res.body = body;
        res
    }

    /// A Plane-style error body: `{"error": "..."}`.
    pub fn error(status: u16, message: &str) -> Response {
        Response::json(status, &serde_json::json!({ "error": message }))
    }

    /// An empty `204 No Content` response.
    pub fn no_content() -> Response {
        Response::new(204)
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Response {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Serialize the response onto a writer as HTTP/1.1.
    pub fn write_to<W: Write>(&self, w: &mut W) -> io::Result<()> {
        let reason = reason_phrase(self.status);
        write!(w, "HTTP/1.1 {} {}\r\n", self.status, reason)?;

        let mut has_content_type = false;
        for (name, value) in &self.headers {
            if name.eq_ignore_ascii_case("content-type") {
                has_content_type = true;
            }
            write!(w, "{}: {}\r\n", name, value)?;
        }
        if !has_content_type && !self.body.is_empty() {
            write!(w, "Content-Type: application/json\r\n")?;
        }
        write!(w, "Content-Length: {}\r\n", self.body.len())?;
        write!(w, "\r\n")?;
        w.write_all(&self.body)?;
        w.flush()
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_status_line_and_body() {
        let res = Response::error(404, "missing");
        let mut buf = Vec::new();
        res.write_to(&mut buf).unwrap();
        let text = String::from_utf8(buf).unwrap();
        assert!(text.starts_with("HTTP/1.1 404 Not Found\r\n"));
        assert!(text.contains("Content-Type: application/json\r\n"));
        assert!(text.contains("Content-Length: 19\r\n"));
        assert!(text.ends_with(r#"{"error":"missing"}"#));
    }

    #[test]
    fn no_content_has_zero_length_body() {
        let res = Response::no_content();
        let mut buf = Vec::new();
        res.write_to(&mut buf).unwrap();
        let text = String::from_utf8(buf).unwrap();
        assert!(text.starts_with("HTTP/1.1 204 No Content\r\n"));
        assert!(text.contains("Content-Length: 0\r\n"));
    }
}
