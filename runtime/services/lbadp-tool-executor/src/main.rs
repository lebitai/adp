use std::net::SocketAddr;

use adp_contracts::{ToolInvocationRecord, ToolInvocationRequest};
use axum::{
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use tower_http::trace::TraceLayer;
use tracing::info;
use uuid::Uuid;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("tool_executor=debug,tower_http=info")
        .init();

    let app = Router::new()
        .route("/healthz", get(health))
        .route("/v1/tools/invoke", post(invoke_tool))
        .layer(TraceLayer::new_for_http());

    let addr = SocketAddr::from(([127, 0, 0, 1], 8083));
    info!(%addr, "tool executor listening");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok", "service": "lbadp-tool-executor" }))
}

async fn invoke_tool(Json(payload): Json<ToolInvocationRequest>) -> impl IntoResponse {
    let record = ToolInvocationRecord {
        id: format!("inv_{}", Uuid::new_v4()),
        tool_name: payload.tool.name,
        transport: payload.tool.transport,
        status: "accepted".to_string(),
        trace_id: payload.trace_id,
        payload: serde_json::json!({
            "endpoint": payload.tool.endpoint,
            "auth_scope": payload.tool.auth_scope,
            "request": payload.payload
        }),
    };
    (axum::http::StatusCode::ACCEPTED, Json(record))
}
