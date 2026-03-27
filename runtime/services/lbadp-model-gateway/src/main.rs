use std::{env, net::SocketAddr};

use adp_contracts::{GatewayRequest, GatewayResponse, NormalizedToolCall};
use axum::{
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use reqwest::Client;
use tower_http::trace::TraceLayer;
use tracing::{error, info};

#[derive(Clone)]
struct AppState {
    http_client: Client,
    model_name: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("lbadp_model_gateway=debug,tower_http=info")
        .init();

    let addr =
        env::var("MODEL_GATEWAY_LISTEN_ADDR").unwrap_or_else(|_| "127.0.0.1:8082".to_string());
    let state = AppState {
        http_client: Client::new(),
        model_name: env::var("LBADP_MODEL_NAME").unwrap_or_else(|_| "gpt-4o-mini".to_string()),
    };

    let app = Router::new()
        .route("/healthz", get(health))
        .route("/v1/chat", post(chat))
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = addr.parse().expect("valid model gateway address");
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

async fn chat(
    axum::extract::State(state): axum::extract::State<AppState>,
    Json(payload): Json<GatewayRequest>,
) -> impl IntoResponse {
    match forward_request(&state, payload).await {
        Ok(response) => (StatusCode::OK, Json(response)).into_response(),
        Err(err) => {
            error!(?err, "model gateway request failed");
            (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "error": format!("model gateway failed: {err}") })),
            )
                .into_response()
        }
    }
}

async fn forward_request(
    state: &AppState,
    payload: GatewayRequest,
) -> Result<GatewayResponse, reqwest::Error> {
    let (base_url, api_key) = provider_config(&payload.provider);
    if api_key.is_empty() && payload.provider == "hosted-openai" {
        return Ok(stub_response(payload, "missing_openai_api_key"));
    }

    let tools = payload
        .tools
        .iter()
        .map(|tool| {
            serde_json::json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.input_schema,
                }
            })
        })
        .collect::<Vec<_>>();

    let request_body = serde_json::json!({
        "model": state.model_name,
        "messages": [
            {
                "role": "user",
                "content": payload.prompt
            }
        ],
        "tools": tools,
        "tool_choice": if payload.tools.is_empty() { serde_json::Value::Null } else { serde_json::json!("auto") }
    });

    let mut request = state
        .http_client
        .post(format!("{base_url}/chat/completions"))
        .json(&request_body);
    if !api_key.is_empty() {
        request = request.bearer_auth(api_key);
    }

    let response = request.send().await?;
    if !response.status().is_success() {
        return Ok(stub_response(payload, "upstream_error"));
    }

    let body = response.json::<serde_json::Value>().await?;
    let choice = body
        .get("choices")
        .and_then(|choices| choices.as_array())
        .and_then(|choices| choices.first())
        .cloned()
        .unwrap_or_default();
    let message = choice.get("message").cloned().unwrap_or_default();
    let text = extract_text(&message);
    let finish_reason = choice
        .get("finish_reason")
        .and_then(|value| value.as_str())
        .unwrap_or("stop")
        .to_string();
    let tool_calls = message
        .get("tool_calls")
        .and_then(|value| value.as_array())
        .map(|calls| {
            calls
                .iter()
                .filter_map(|call| {
                    let function = call.get("function")?;
                    let name = function.get("name")?.as_str()?.to_string();
                    let arguments = function
                        .get("arguments")
                        .and_then(|value| value.as_str())
                        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())
                        .unwrap_or_else(|| serde_json::json!({}));
                    Some(NormalizedToolCall { name, arguments })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(GatewayResponse {
        provider: payload.provider,
        finish_reason,
        text,
        tool_calls,
        trace_id: payload.trace_id,
    })
}

fn provider_config(provider: &str) -> (String, String) {
    match provider {
        "openai-compatible" => (
            env::var("OPENAI_COMPATIBLE_BASE_URL")
                .unwrap_or_else(|_| "http://localhost:8000/v1".to_string()),
            env::var("OPENAI_COMPATIBLE_API_KEY").unwrap_or_default(),
        ),
        _ => (
            env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".to_string()),
            env::var("OPENAI_API_KEY").unwrap_or_default(),
        ),
    }
}

fn extract_text(message: &serde_json::Value) -> String {
    if let Some(content) = message.get("content").and_then(|value| value.as_str()) {
        return content.to_string();
    }
    if let Some(parts) = message.get("content").and_then(|value| value.as_array()) {
        let texts = parts
            .iter()
            .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
            .collect::<Vec<_>>();
        if !texts.is_empty() {
            return texts.join("\n");
        }
    }
    String::new()
}

fn stub_response(payload: GatewayRequest, reason: &str) -> GatewayResponse {
    let finish_reason = if payload.tools.is_empty() {
        "stop"
    } else {
        "tool_call"
    };
    GatewayResponse {
        provider: payload.provider,
        finish_reason: finish_reason.to_string(),
        text: format!(
            "fallback response ({reason}) for prompt: {}",
            payload.prompt
        ),
        tool_calls: payload
            .tools
            .iter()
            .take(1)
            .map(|tool| NormalizedToolCall {
                name: tool.name.clone(),
                arguments: serde_json::json!({ "source": "lbadp-model-gateway-fallback" }),
            })
            .collect(),
        trace_id: payload.trace_id,
    }
}
