//! Local HTTP server for the interactive Vela AST playground.

mod assets;
mod http;

#[cfg(test)]
mod tests;

use std::io;
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};
use vela_inspect::{Analysis, SAMPLES};

const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    pub(crate) fn new(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type,
            body,
        }
    }

    pub(crate) fn text(status: u16, body: &str) -> Self {
        Self::new(
            status,
            "text/plain; charset=utf-8",
            body.as_bytes().to_vec(),
        )
    }

    pub(crate) fn json(value: &Value) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Self::new(200, "application/json; charset=utf-8", body),
            Err(error) => Self::text(500, &format!("could not serialize response: {error}")),
        }
    }
}

pub fn serve(port: u16, initial_source: String) -> io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let address = listener.local_addr()?;
    println!("Vela playground running at http://{address}/");
    println!("Press Ctrl+C to stop.");
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let initial = initial_source.clone();
                std::thread::spawn(move || {
                    if let Err(error) = handle(stream, &initial) {
                        eprintln!("playground request failed: {error}");
                    }
                });
            }
            Err(error) => eprintln!("playground accept failed: {error}"),
        }
    }
    Ok(())
}

fn handle(mut stream: TcpStream, initial: &str) -> io::Result<()> {
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
    let request = match http::read_request(&mut stream) {
        Ok(request) => request,
        Err(error) => {
            let response = Response::text(400, &format!("bad request: {error}"));
            return http::write_response(&mut stream, response);
        }
    };
    let response = route(&request.method, &request.path, &request.body, initial);
    http::write_response(&mut stream, response)
}

pub(crate) fn route(method: &str, path: &str, body: &[u8], initial: &str) -> Response {
    let path = path.split('?').next().unwrap_or(path);
    match method {
        "GET" => get_route(path, initial),
        "POST" if path == "/api/analyze" => analyze(body),
        _ => Response::text(404, "Not found"),
    }
}

fn get_route(path: &str, initial: &str) -> Response {
    match path {
        "/" => Response::new(
            200,
            "text/html; charset=utf-8",
            assets::INDEX_HTML.as_bytes().to_vec(),
        ),
        "/app.js" => Response::new(
            200,
            "text/javascript; charset=utf-8",
            assets::APP_JS.as_bytes().to_vec(),
        ),
        "/style.css" => Response::new(
            200,
            "text/css; charset=utf-8",
            assets::STYLE_CSS.as_bytes().to_vec(),
        ),
        "/api/samples" => samples_response(initial),
        "/health" => Response::text(200, "ok"),
        _ => Response::text(404, "Not found"),
    }
}

fn samples_response(initial: &str) -> Response {
    let samples = SAMPLES
        .iter()
        .map(|sample| {
            json!({
                "name": sample.name,
                "expectsErrors": sample.expects_errors,
                "source": sample.source,
            })
        })
        .collect::<Vec<_>>();
    Response::json(&json!({ "samples": samples, "initial": initial }))
}

fn analyze(body: &[u8]) -> Response {
    if body.len() > MAX_SOURCE_BYTES {
        return Response::text(413, "source is too large");
    }
    let value: Value = match serde_json::from_slice(body) {
        Ok(value) => value,
        Err(error) => return Response::text(400, &format!("invalid JSON: {error}")),
    };
    let Some(source) = value.get("source").and_then(Value::as_str) else {
        return Response::text(400, "missing string field `source`");
    };
    Response::json(&Analysis::analyze(source).to_json())
}
