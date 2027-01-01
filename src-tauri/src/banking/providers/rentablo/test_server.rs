//! Minimal HTTP server that stands in for Rentablo in tests.

use std::{
    io::{
        Read,
        Write,
    },
    net::TcpListener,
    sync::{
        Arc,
        Mutex,
    },
};

pub struct Request {
    pub method: String,
    /// Path including the query string.
    pub target: String,
    pub authorization: Option<String>,
    pub body: String,
}

pub struct TestServer {
    pub base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl TestServer {
    /// Answers every request with the status and JSON that `answer` returns for it.
    pub fn start(answer: impl Fn(&Request) -> (u16, String) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}/api", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();

        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let request = read_request(&mut stream);
                seen.lock().unwrap().push(format!("{} {}", request.method, request.target));
                let (status, body) = answer(&request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
            }
        });

        Self { base_url, requests }
    }

    /// All requests so far as `METHOD /path?query`.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> Request {
    let mut data = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let count = stream.read(&mut chunk).unwrap();
        data.extend_from_slice(&chunk[..count]);
        let text = String::from_utf8_lossy(&data).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let header = |name: &str| {
                head.lines()
                    .filter_map(|line| line.split_once(": "))
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.to_string())
            };
            let length: usize = header("content-length").map_or(0, |value| value.parse().unwrap());
            if body.len() >= length {
                let mut start = head.split_whitespace();
                return Request {
                    method: start.next().unwrap().to_string(),
                    target: start.next().unwrap().to_string(),
                    authorization: header("authorization"),
                    body: body.to_string(),
                };
            }
        }
        assert!(count > 0, "connection closed before the request was complete");
    }
}
