use std::net::SocketAddr;

use adp_contracts::{GatewayRequest, GatewayResponse};
use axum::{
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use tower_http::trace::TraceLayer;
use tracing::info;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("model_gateway=debug,tower_http=info")
        .init();

    let app = Router::new()
        .route("/healthz", get(health))
        .route("/v1/chat", post(chat))
        .layer(TraceLayer::new_for_http());

    let addr = SocketAddr::from(([127, 0, 0, 1], 8082));
    info!(%addr, "model gateway listening");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "service": "lbadp-model-gateway",
        "providers": ["hosted-openai", "openai-compatible"]
    }))
}

async fn chat(Json(payload): Json<GatewayRequest>) -> impl IntoResponse {
    let finish_reason = if payload.tools.is_empty() {
        "stop"
    } else {
        "tool_call"
    };
    let response = GatewayResponse {
        provider: payload.provider,
        finish_reason: finish_reason.to_string(),
        text: format!("Normalized response for prompt: {}", payload.prompt),
        tool_calls: payload
            .tools
            .iter()
            .take(1)
            .map(|tool| adp_contracts::NormalizedToolCall {
                name: tool.name.clone(),
                arguments: serde_json::json!({ "source": "lbadp-model-gateway" }),
            })
            .collect(),
        trace_id: payload.trace_id,
    };
    Json(response)
}
