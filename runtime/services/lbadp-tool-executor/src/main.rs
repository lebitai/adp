use std::{net::SocketAddr, time::Duration};

use adp_contracts::{ToolInvocationRecord, ToolInvocationRequest};
use axum::{
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use reqwest::Client;
use tower_http::trace::TraceLayer;
use tracing::{error, info};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    http_client: Client,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("lbadp_tool_executor=debug,tower_http=info")
        .init();

    let state = AppState {
        http_client: Client::new(),
    };
    let app = Router::new()
        .route("/healthz", get(health))
        .route("/v1/tools/invoke", post(invoke_tool))
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr = SocketAddr::from(([127, 0, 0, 1], 8083));
    info!(%addr, "tool executor listening");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok", "service": "lbadp-tool-executor" }))
}

async fn invoke_tool(
    axum::extract::State(state): axum::extract::State<AppState>,
    Json(payload): Json<ToolInvocationRequest>,
) -> impl IntoResponse {
    let invocation_id = format!("inv_{}", Uuid::new_v4());
    let result = match payload.tool.transport.as_str() {
        "http" | "http_json" => invoke_http_tool(&state.http_client, &payload).await,
        "grpc" => Ok(serde_json::json!({
            "status": "unsupported_transport",
            "message": "generic gRPC tool execution is not implemented in this bootstrap"
        })),
        "mcp" | "mcp_client" => Ok(serde_json::json!({
            "status": "unsupported_transport",
            "message": "MCP client tool execution is reserved for integration adapters"
        })),
        _ => Ok(serde_json::json!({
            "status": "unsupported_transport",
            "message": format!("unsupported transport: {}", payload.tool.transport)
        })),
    };

    match result {
        Ok(output) => (
            StatusCode::ACCEPTED,
            Json(ToolInvocationRecord {
                id: invocation_id,
                tool_name: payload.tool.name,
                transport: payload.tool.transport,
                status: "accepted".to_string(),
                trace_id: payload.trace_id,
                payload: output,
            }),
        )
            .into_response(),
        Err(err) => {
            error!(?err, "tool invocation failed");
            (
                StatusCode::BAD_GATEWAY,
                Json(ToolInvocationRecord {
                    id: invocation_id,
                    tool_name: payload.tool.name,
                    transport: payload.tool.transport,
                    status: "failed".to_string(),
                    trace_id: payload.trace_id,
                    payload: serde_json::json!({ "error": err.to_string() }),
                }),
            )
                .into_response()
        }
    }
}

async fn invoke_http_tool(
    client: &Client,
    payload: &ToolInvocationRequest,
) -> Result<serde_json::Value, reqwest::Error> {
    let request = client
        .post(&payload.tool.endpoint)
        .timeout(Duration::from_millis(payload.tool.timeout_ms))
        .header("content-type", "application/json")
        .header("x-lbadp-trace-id", &payload.trace_id)
        .json(&payload.payload);

    let response = request.send().await?;
    let status = response.status().as_u16();
    let body = response
        .json::<serde_json::Value>()
        .await
        .unwrap_or_else(|_| serde_json::json!({}));

    let normalized = if let Some(success) = body.get("success").and_then(|value| value.as_bool()) {
        if success {
            serde_json::json!({
                "success": true,
                "data": body.get("data").cloned().unwrap_or_else(|| serde_json::json!({})),
            })
        } else {
            serde_json::json!({
                "success": false,
                "error_code": body.get("error_code").cloned().unwrap_or_else(|| serde_json::json!("tool_failed")),
                "error_message": body.get("error_message").cloned().unwrap_or_else(|| serde_json::json!("tool_failed")),
                "retryable": body.get("retryable").cloned().unwrap_or_else(|| serde_json::json!(false)),
            })
        }
    } else {
        serde_json::json!({
            "success": status >= 200 && status < 300,
            "data": body,
        })
    };

    Ok(serde_json::json!({
        "endpoint": payload.tool.endpoint,
        "auth_scope": payload.tool.auth_scope,
        "request": payload.payload,
        "response_status": status,
        "response_body": normalized
    }))
}
