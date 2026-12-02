//! Desktop app (`--features desktop`): the same page in its own window
//! (Tauri, using the system's web view) instead of a browser tab.

use std::net::TcpStream;
use std::thread;
use std::time::{Duration, Instant};

use tauri::{Url, WebviewUrl, WebviewWindowBuilder};

use crate::game::BoxError;
use crate::web;

/// How long to wait for the built-in server before showing the window anyway.
const SERVER_WAIT: Duration = Duration::from_secs(10);

/// Starts the built-in server, then opens the page in a desktop window.
/// Closing the window quits the app.
pub fn run() -> Result<(), BoxError> {
    thread::spawn(|| {
        // If the address is taken, another chess-analyzer is already serving
        // the same page, and the window just uses that one.
        if let Err(err) = web::serve(false) {
            eprintln!("built-in server not started: {err}");
        }
    });
    wait_for_server();
    let url = Url::parse(&format!("http://{}", web::ADDRESS))?;
    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
                .title("chess-analyzer")
                .inner_size(1300.0, 880.0)
                .min_inner_size(380.0, 600.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}

/// Waits until the server answers, so the window never shows an error page.
fn wait_for_server() {
    let started = Instant::now();
    while TcpStream::connect(web::ADDRESS).is_err() && started.elapsed() < SERVER_WAIT {
        thread::sleep(Duration::from_millis(50));
    }
}
