//! The websocket client against a fake browser: round trips, large messages, pings, errors, closing.

use hints::cdp::{CdpError, Conn};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tungstenite::Message;

struct Fake {
    port: u16,
    pongs: Arc<Mutex<Vec<Vec<u8>>>>,
}

/// A browser that answers each request according to its method.
fn fake() -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let pongs = Arc::new(Mutex::new(vec![]));
    let seen = pongs.clone();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        loop {
            let msg = match ws.read() {
                Ok(m) => m,
                Err(_) => return,
            };
            match msg {
                Message::Pong(p) => seen.lock().unwrap().push(p.to_vec()),
                Message::Close(_) => return,
                Message::Text(t) => {
                    let req: Value = serde_json::from_str(t.as_str()).unwrap();
                    let (id, method) = (
                        req["id"].clone(),
                        req["method"].as_str().unwrap().to_string(),
                    );
                    let reply = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, v: Value| {
                        ws.send(Message::text(v.to_string())).unwrap()
                    };
                    match method.as_str() {
                        "big" => {
                            ws.send(Message::Ping(b"hi".to_vec().into())).unwrap();
                            reply(
                                &mut ws,
                                json!({"id": id, "result": {"x": "a".repeat(70000)}}),
                            );
                        }
                        "fail" => reply(&mut ws, json!({"id": id, "error": {"message": "nope"}})),
                        "event_first" => {
                            reply(&mut ws, json!({"method": "Page.loaded"}));
                            reply(&mut ws, json!({"id": 999, "result": {"someone": "else"}}));
                            reply(&mut ws, json!({"id": id, "result": {"ok": 1}}));
                        }
                        "close" => {
                            let _ = ws.close(None);
                            let _ = ws.flush();
                            return;
                        }
                        "Runtime.evaluate" => {
                            let expr = req["params"]["expression"].as_str().unwrap_or("");
                            assert_eq!(req["params"]["returnByValue"], json!(true));
                            let result = match expr {
                                "throw" => json!({"exceptionDetails": {"text": "Uncaught"}}),
                                "undefined" => json!({"result": {"type": "undefined"}}),
                                _ => json!({"result": {"type": "number", "value": 42}}),
                            };
                            reply(&mut ws, json!({"id": id, "result": result}));
                        }
                        _ => reply(&mut ws, json!({"id": id, "result": req["params"]})), // echo
                    }
                }
                _ => {}
            }
        }
    });
    Fake { port, pongs }
}

fn connect(f: &Fake) -> Conn {
    Conn::connect(&format!("ws://127.0.0.1:{}/devtools/page/X", f.port)).unwrap()
}

#[test]
fn round_trip_and_large_request() {
    let f = fake();
    let mut c = connect(&f);
    assert_eq!(c.call("echo", json!({"a": 1})).unwrap(), json!({"a": 1}));
    let big = json!({"s": "é".repeat(40000)}); // over 64 KB on the wire
    assert_eq!(c.call("echo", big.clone()).unwrap(), big);
}

#[test]
fn large_response_and_ping() {
    let f = fake();
    let mut c = connect(&f);
    assert_eq!(
        c.call("big", json!({})).unwrap()["x"]
            .as_str()
            .unwrap()
            .len(),
        70000
    );
    for _ in 0..50 {
        if !f.pongs.lock().unwrap().is_empty() {
            break;
        }
        // the pong goes out with the next call
        c.call("echo", json!({})).unwrap();
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(f.pongs.lock().unwrap().first(), Some(&b"hi".to_vec()));
}

#[test]
fn events_and_other_answers_before_ours_are_skipped() {
    let f = fake();
    assert_eq!(
        connect(&f).call("event_first", json!({})).unwrap(),
        json!({"ok": 1})
    );
}

#[test]
fn errors_and_close() {
    let f = fake();
    let mut c = connect(&f);
    assert_eq!(c.call("fail", json!({})).unwrap_err().to_string(), "nope");
    let err: CdpError = c.call("close", json!({})).unwrap_err();
    assert!(err.to_string().contains("closed"), "{err}");
}

#[test]
fn eval_returns_the_value_and_reports_page_exceptions() {
    let f = fake();
    let mut c = connect(&f);
    assert_eq!(c.eval("6 * 7").unwrap(), json!(42));
    assert_eq!(c.eval("undefined").unwrap(), Value::Null);
    let err = c.eval("throw").unwrap_err().to_string();
    assert!(
        err.contains("page script failed") && err.contains("Uncaught"),
        "{err}"
    );
}

#[test]
fn nothing_listening_is_an_error_not_a_hang() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let started = std::time::Instant::now();
    assert!(
        Conn::connect_timeout(&format!("ws://127.0.0.1:{port}/x"), Duration::from_secs(1)).is_err()
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_peer_that_never_answers_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        let _ = ws.read(); // reads the request and says nothing
        thread::sleep(Duration::from_secs(5));
    });
    let mut c = Conn::connect_timeout(
        &format!("ws://127.0.0.1:{port}/x"),
        Duration::from_millis(300),
    )
    .unwrap();
    let started = std::time::Instant::now();
    assert!(c.call("echo", json!({})).is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_non_websocket_listener_fails_the_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        use std::io::{Read, Write};
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = s.read(&mut buf);
        let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    });
    assert!(
        Conn::connect_timeout(&format!("ws://127.0.0.1:{port}/x"), Duration::from_secs(1)).is_err()
    );
}
