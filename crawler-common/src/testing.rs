//! Test utilities shared across crawler plugins.
//!
//! Provides a minimal local HTTP server so that plugins can be tested without
//! relying on external network access.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

/// robots.txt that disallows every path for every user agent.
pub const DISALLOW_ALL_ROBOTS_TXT: &str = "User-agent: *\nDisallow: /\n";

const TEST_PAGE_HTML: &str = "<html><head><title>Local Test Page</title></head>\
<body><h1>Local Test Page</h1><p>Local test content for crawler plugins.</p></body></html>";

/// Start a local HTTP server in a background thread and return the URL of a
/// page on it (e.g. `http://127.0.0.1:12345/page`).
///
/// `robots_txt` is served at `/robots.txt`; `None` makes that path return 404.
/// Every other path returns a fixed HTML page. Each call binds a fresh port,
/// so robots.txt caches keyed by URL never leak between tests. The server
/// thread lives until the test process exits.
pub fn start_test_server(robots_txt: Option<&'static str>) -> String {
    serve(robots_txt, TEST_PAGE_HTML)
}

/// Like [`start_test_server`], but serves `page_html` and has no robots.txt.
pub fn start_test_server_with_page(page_html: &'static str) -> String {
    serve(None, page_html)
}

fn serve(robots_txt: Option<&'static str>, page_html: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test server");
    let addr = listener.local_addr().expect("local test server address");

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // Ignore per-connection failures so one broken client does not stop the server.
            let _ = handle_connection(stream, robots_txt, page_html);
        }
    });

    format!("http://{addr}/page")
}

fn handle_connection(
    stream: TcpStream,
    robots_txt: Option<&str>,
    page_html: &str,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    // Drain headers so the client does not see a reset before reading the response.
    let mut header = String::new();
    while reader.read_line(&mut header)? > 0 && header != "\r\n" {
        header.clear();
    }

    let path = request_line.split_whitespace().nth(1).unwrap_or("/");
    let (status, content_type, body) = match (path, robots_txt) {
        ("/robots.txt", Some(robots)) => ("200 OK", "text/plain", robots),
        ("/robots.txt", None) => ("404 Not Found", "text/plain", "not found"),
        _ => ("200 OK", "text/html; charset=utf-8", page_html),
    };

    let mut writer = &stream;
    write!(
        writer,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    writer.flush()
}
