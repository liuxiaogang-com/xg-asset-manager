use axum::{Router, http::header, response::Html, routing::get};

/// Public application shell. Private data and session cookies are owned by the server.
pub fn router() -> Router {
    Router::new()
        .route("/", get(async || Html(include_str!("index.html"))))
        .route(
            "/favicon.png",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../../../assets/favicon.png").as_slice(),
                )
            }),
        )
        .route(
            "/app.css",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("app.css"),
                )
            }),
        )
        .route(
            "/app.js",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("app.js"),
                )
            }),
        )
}
