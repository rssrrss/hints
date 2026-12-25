//! A small Chrome DevTools Protocol client over a websocket.

use serde_json::{Value, json};
use std::fmt;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

#[derive(Debug)]
pub struct CdpError(pub String);

impl fmt::Display for CdpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CdpError {}

impl From<std::io::Error> for CdpError {
    fn from(e: std::io::Error) -> Self {
        CdpError(e.to_string())
    }
}

impl From<tungstenite::Error> for CdpError {
    fn from(e: tungstenite::Error) -> Self {
        CdpError(match e {
            tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
                "connection closed by the browser".into()
            }
            other => other.to_string(),
        })
    }
}

pub type Result<T> = std::result::Result<T, CdpError>;

/// One websocket to a page target.
pub struct Conn {
    ws: WebSocket<TcpStream>,
    next_id: u64,
}

impl Conn {
    pub fn connect(url: &str) -> Result<Conn> {
        Self::connect_timeout(url, Duration::from_secs(3))
    }

    pub fn connect_timeout(url: &str, timeout: Duration) -> Result<Conn> {
        let rest = url
            .strip_prefix("ws://")
            .ok_or_else(|| CdpError(format!("not a ws:// url: {url}")))?;
        let host = rest.split('/').next().unwrap_or("");
        let addr: SocketAddr = host
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| CdpError(format!("cannot resolve {host}")))?;
        let stream = TcpStream::connect_timeout(&addr, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let (ws, _) = tungstenite::client(url, stream)
            .map_err(|e| CdpError(format!("websocket handshake failed: {e}")))?;
        Ok(Conn { ws, next_id: 0 })
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let want = self.next_id;
        self.ws.send(Message::text(
            json!({"id": want, "method": method, "params": params}).to_string(),
        ))?;
        loop {
            match self.ws.read()? {
                Message::Text(t) => {
                    let msg: Value =
                        serde_json::from_str(t.as_str()).map_err(|e| CdpError(e.to_string()))?;
                    if msg.get("id").and_then(Value::as_u64) == Some(want) {
                        if let Some(err) = msg.get("error") {
                            return Err(CdpError(
                                err.get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("CDP error")
                                    .to_string(),
                            ));
                        }
                        return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
                    }
                }
                Message::Close(_) => {
                    return Err(CdpError("connection closed by the browser".into()));
                }
                _ => {} // pings are answered by tungstenite; binary frames and events are not ours
            }
        }
    }

    /// Run a JavaScript expression in the page and return its value.
    pub fn eval(&mut self, expression: &str) -> Result<Value> {
        let r = self.call(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true}),
        )?;
        if let Some(d) = r.get("exceptionDetails") {
            return Err(CdpError(format!(
                "page script failed: {}",
                d.get("text").and_then(Value::as_str).unwrap_or("")
            )));
        }
        Ok(r.pointer("/result/value").cloned().unwrap_or(Value::Null))
    }

    pub fn close(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.close();
    }
}

/// A plain HTTP request to the browser's debug port (localhost, no TLS), body parsed as JSON. The debug port keeps
/// the connection open after answering, so the body is read by its Content-Length, not until the connection closes.
pub fn http_json(port: u16, method: &str, path: &str) -> Result<Value> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    // HTTP/1.1: the debug port closes the connection without an answer to HTTP/1.0 requests
    s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n\r\n").as_bytes())?;
    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let find = |raw: &[u8]| raw.windows(4).position(|w| w == b"\r\n\r\n");
    let head_end = loop {
        if let Some(i) = find(&raw) {
            break i;
        }
        match s.read(&mut chunk)? {
            0 => {
                return Err(CdpError(
                    "the debug port closed the connection without answering".into(),
                ));
            }
            n => raw.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
    let status = head.lines().next().unwrap_or("").to_string();
    if !status.contains(" 200 ") {
        return Err(CdpError(format!("debug port answered: {status}")));
    }
    let length = head.lines().find_map(|l| {
        l.split_once(':')
            .filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
    });
    let mut body = raw[head_end + 4..].to_vec();
    match length {
        Some(n) => {
            while body.len() < n {
                match s.read(&mut chunk)? {
                    0 => break,
                    k => body.extend_from_slice(&chunk[..k]),
                }
            }
            body.truncate(n);
        }
        None => {
            // no length: read until the peer closes; a timeout ends it too
            while let Ok(k) = s.read(&mut chunk) {
                if k == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..k]);
            }
        }
    }
    serde_json::from_slice(&body)
        .map_err(|e| CdpError(format!("bad JSON from the debug port: {e}")))
}

/// The tabs (and other targets) the browser lists on its debug port.
pub fn list_tabs(port: u16) -> Result<Vec<Value>> {
    match http_json(port, "GET", "/json/list")? {
        Value::Array(v) => Ok(v),
        _ => Err(CdpError("unexpected tab list".into())),
    }
}
