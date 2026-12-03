//! Desktop app (`--features desktop`): the same page in its own window
//! (Tauri, using the system's web view) instead of a browser tab.
//!
//! No network port is opened: the window loads `app://localhost/`, a private
//! address that only exists inside this app, and each of its requests is
//! handed straight to the same router the browser version serves.

use tauri::http::{Request, Response};
use tauri::{Url, WebviewUrl, WebviewWindowBuilder};
use tower::ServiceExt;

use crate::game::BoxError;
use crate::web;

/// Opens the page in a desktop window. Closing the window quits the app.
pub fn run() -> Result<(), BoxError> {
    let app = web::router();
    let start = Url::parse("app://localhost/")?;
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("app", move |_context, request, responder| {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(answer(app, request).await);
            });
        })
        .setup(move |handle| {
            WebviewWindowBuilder::new(handle, "main", WebviewUrl::CustomProtocol(start.clone()))
                .title("chess-analyzer")
                .inner_size(1300.0, 880.0)
                .min_inner_size(380.0, 600.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}

/// Runs one request from the window through the router and returns its answer.
async fn answer(app: axum::Router, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let response = match app.oneshot(request.map(axum::body::Body::from)).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let (parts, body) = response.into_parts();
    match axum::body::to_bytes(body, usize::MAX).await {
        Ok(bytes) => Response::from_parts(parts, bytes.to_vec()),
        // Never pretend it worked: an empty "200 OK" would hide the failure.
        Err(err) => {
            let mut failed = Response::new(err.to_string().into_bytes());
            *failed.status_mut() = tauri::http::StatusCode::INTERNAL_SERVER_ERROR;
            failed
        }
    }
}
