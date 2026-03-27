use std::{env, net::SocketAddr, time::Duration};

use adp_contracts::{RunEvent, WebhookEnvelope};
use async_nats::Subscriber;
use axum::{
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use futures_util::StreamExt;
use hmac::{Hmac, Mac};
use reqwest::Client;
use serde::Deserialize;
use sha2::Sha256;
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use tower_http::trace::TraceLayer;
use tracing::{error, info, warn};
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
struct DispatcherState {
    pool: PgPool,
    http_client: Client,
    max_attempts: i32,
    backoff_ms: u64,
}

#[derive(Debug, Deserialize)]
struct DeliveryRequest {
    tenant: String,
    app: String,
    assistant: String,
    session_id: String,
    run_id: String,
    trace_id: String,
    event_type: String,
    #[serde(default)]
    payload: serde_json::Value,
    signing_secret: String,
}

#[derive(Debug)]
struct WebhookTarget {
    id: String,
    url: String,
    signing_secret: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("lbadp_event_dispatcher=debug,tower_http=info")
        .init();

    let nats_url = env::var("NATS_URL").unwrap_or_else(|_| "nats://localhost:4222".to_string());
    let database_url = env::var("CONTROL_PLANE_DATABASE_URL")
        .or_else(|_| env::var("RUNTIME_DATABASE_URL"))
        .unwrap_or_else(|_| "postgres://lebitadp:lebitadp@localhost:5432/lebitadp".to_string());
    let run_events_subject = env::var("LBADP_NATS_SUBJECT_RUN_EVENTS")
        .unwrap_or_else(|_| "lbadp.run_events".to_string());
    let addr =
        env::var("EVENT_DISPATCHER_LISTEN_ADDR").unwrap_or_else(|_| "127.0.0.1:8084".to_string());
    let max_attempts = env::var("LBADP_DELIVERY_MAX_ATTEMPTS")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(3);
    let backoff_ms = env::var("LBADP_DELIVERY_BACKOFF_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(200);

    let nats_client = async_nats::connect(&nats_url)
        .await
        .expect("nats connection");
    let subscriber = nats_client
        .subscribe(run_events_subject.clone())
        .await
        .expect("run events subscription");
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .expect("dispatcher database connection");
    let state = DispatcherState {
        pool,
        http_client: Client::new(),
        max_attempts,
        backoff_ms,
    };
    tokio::spawn(consume_run_events(subscriber, state.clone()));

    let app = Router::new()
        .route("/healthz", get(health))
        .route("/v1/deliveries", post(create_delivery))
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = addr.parse().expect("valid dispatcher address");
    info!(%addr, subject = %run_events_subject, "event dispatcher listening");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "service": "lbadp-event-dispatcher",
        "retry_strategy": "exponential_backoff"
    }))
}

async fn create_delivery(
    axum::extract::State(state): axum::extract::State<DispatcherState>,
    Json(payload): Json<DeliveryRequest>,
) -> impl IntoResponse {
    let target = WebhookTarget {
        id: "manual".to_string(),
        url: "manual".to_string(),
        signing_secret: payload.signing_secret.clone(),
    };
    let envelope = build_envelope(&payload, &target);
    let idempotency_key = format!("manual:{}:{}", payload.event_type, payload.run_id);
    let status = deliver_with_retry(&state, &target, &envelope, &idempotency_key).await;

    (status, Json(envelope))
}

async fn consume_run_events(mut subscriber: Subscriber, state: DispatcherState) {
    while let Some(message) = subscriber.next().await {
        match serde_json::from_slice::<RunEvent>(&message.payload) {
            Ok(event) => {
                if let Err(err) = dispatch_event(&state, event).await {
                    error!(?err, "failed to dispatch run event");
                }
            }
            Err(err) => {
                error!(?err, "failed to decode run event payload");
            }
        }
    }
}

async fn dispatch_event(state: &DispatcherState, event: RunEvent) -> Result<(), sqlx::Error> {
    let endpoints = load_webhook_endpoints(&state.pool, &event.app).await?;
    if endpoints.is_empty() {
        warn!(app = %event.app, event_id = %event.id, "no webhook endpoints configured for app");
        return Ok(());
    }

    for endpoint in endpoints {
        let idempotency_key = format!("{}:{}", event.id, endpoint.id);
        if is_already_terminal(&state.pool, &idempotency_key).await? {
            info!(idempotency_key = %idempotency_key, "skipping already terminal delivery");
            continue;
        }

        let request = DeliveryRequest {
            tenant: event.tenant.clone(),
            app: event.app.clone(),
            assistant: event.assistant.clone(),
            session_id: event.session_id.clone(),
            run_id: event.run_id.clone(),
            trace_id: event.trace_id.clone(),
            event_type: event.event_type.clone(),
            payload: event.payload.clone(),
            signing_secret: endpoint.signing_secret.clone(),
        };
        let envelope = build_envelope(&request, &endpoint);
        let _ = deliver_with_retry(state, &endpoint, &envelope, &idempotency_key).await;
    }

    Ok(())
}

async fn load_webhook_endpoints(
    pool: &PgPool,
    app_id: &str,
) -> Result<Vec<WebhookTarget>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        select we.id, we.url, we.signing_secret
        from webhook_endpoints we
        left join apps a on a.id = we.app_id
        where (we.app_id = $1 or a.slug = $1) and we.status = 'active'
        "#,
    )
    .bind(app_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| WebhookTarget {
            id: row.get("id"),
            url: row.get("url"),
            signing_secret: row.get("signing_secret"),
        })
        .collect())
}

fn build_envelope(request: &DeliveryRequest, endpoint: &WebhookTarget) -> WebhookEnvelope {
    let delivery_id = format!("delivery_{}", Uuid::new_v4());

    WebhookEnvelope {
        event_id: format!("event_{}", Uuid::new_v4()),
        event_type: request.event_type.clone(),
        occurred_at: Utc::now(),
        tenant: request.tenant.clone(),
        app: request.app.clone(),
        assistant: request.assistant.clone(),
        session_id: request.session_id.clone(),
        run_id: request.run_id.clone(),
        trace_id: request.trace_id.clone(),
        payload: request.payload.clone(),
        signature: String::new(),
        delivery_id,
    }
}

async fn deliver_with_retry(
    state: &DispatcherState,
    endpoint: &WebhookTarget,
    envelope: &WebhookEnvelope,
    idempotency_key: &str,
) -> axum::http::StatusCode {
    let mut attempt = 1;
    let mut last_error = None;

    while attempt <= state.max_attempts {
        let result = deliver_once(
            &state.http_client,
            &state.pool,
            endpoint,
            envelope,
            idempotency_key,
            attempt,
        )
        .await;

        match result {
            Ok(status) if status.is_success() => return axum::http::StatusCode::ACCEPTED,
            Ok(status) => {
                last_error = Some(format!("unexpected response status {}", status.as_u16()));
            }
            Err(err) => {
                last_error = Some(err);
            }
        }

        if attempt < state.max_attempts {
            let backoff = state.backoff_ms * (1_u64 << (attempt - 1) as u32);
            tokio::time::sleep(Duration::from_millis(backoff)).await;
        }
        attempt += 1;
    }

    if let Err(err) = insert_dead_letter(
        &state.pool,
        endpoint,
        envelope,
        idempotency_key,
        last_error.as_deref().unwrap_or("delivery failed"),
    )
    .await
    {
        error!(?err, idempotency_key = %idempotency_key, "failed to insert dead letter");
    }

    axum::http::StatusCode::BAD_GATEWAY
}

async fn deliver_once(
    client: &Client,
    pool: &PgPool,
    endpoint: &WebhookTarget,
    envelope: &WebhookEnvelope,
    idempotency_key: &str,
    attempt_number: i32,
) -> Result<reqwest::StatusCode, String> {
    tokio::time::sleep(Duration::from_millis(10)).await;
    let webhook_body = serde_json::json!({
        "event_id": envelope.event_id,
        "event_type": envelope.event_type,
        "external_session_id": envelope.session_id,
        "external_run_id": envelope.run_id,
        "payload": envelope.payload,
    });
    let raw_body = serde_json::to_vec(&webhook_body).map_err(|err| err.to_string())?;
    let timestamp = Utc::now().timestamp().to_string();
    let signature = sign(&endpoint.signing_secret, &timestamp, &raw_body);
    let response = client
        .post(&endpoint.url)
        .header("content-type", "application/json")
        .header("X-Agent-Platform-Timestamp", &timestamp)
        .header("X-Agent-Platform-Signature", &signature)
        .body(raw_body)
        .send()
        .await;

    let (status_text, response_code, response_body, error_message, status_result) = match response {
        Ok(resp) => {
            let code = resp.status().as_u16() as i32;
            let success = resp.status().is_success();
            let text = resp.text().await.unwrap_or_default();
            (
                if success { "delivered" } else { "failed" },
                Some(code),
                Some(text),
                if success {
                    None
                } else {
                    Some(format!("unexpected response status {}", code))
                },
                Ok(reqwest::StatusCode::from_u16(code as u16)
                    .unwrap_or(reqwest::StatusCode::BAD_GATEWAY)),
            )
        }
        Err(err) => (
            "failed",
            None,
            None,
            Some(err.to_string()),
            Err(err.to_string()),
        ),
    };

    if let Err(err) = sqlx::query(
        r#"
        insert into delivery_attempts (
            id, event_id, endpoint_id, delivery_id, idempotency_key, attempt_number,
            endpoint_url, status, response_code, response_body, error_message, trace_id, created_at
        )
        values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
        "#,
    )
    .bind(format!("attempt_{}", Uuid::new_v4()))
    .bind(&envelope.event_id)
    .bind(&endpoint.id)
    .bind(&envelope.delivery_id)
    .bind(idempotency_key)
    .bind(attempt_number)
    .bind(&endpoint.url)
    .bind(status_text)
    .bind(response_code)
    .bind(response_body)
    .bind(error_message)
    .bind(&envelope.trace_id)
    .bind(Utc::now())
    .execute(pool)
    .await
    {
        error!(?err, idempotency_key = %idempotency_key, "failed to persist delivery attempt");
    }

    status_result
}

async fn is_already_terminal(pool: &PgPool, idempotency_key: &str) -> Result<bool, sqlx::Error> {
    let delivered = sqlx::query_scalar::<_, i64>(
        "select count(1) from delivery_attempts where idempotency_key = $1 and status = 'delivered'",
    )
    .bind(idempotency_key)
    .fetch_one(pool)
    .await?;

    if delivered > 0 {
        return Ok(true);
    }

    let dead_letters = sqlx::query_scalar::<_, i64>(
        "select count(1) from delivery_dead_letters where idempotency_key = $1",
    )
    .bind(idempotency_key)
    .fetch_one(pool)
    .await?;
    Ok(dead_letters > 0)
}

async fn insert_dead_letter(
    pool: &PgPool,
    endpoint: &WebhookTarget,
    envelope: &WebhookEnvelope,
    idempotency_key: &str,
    last_error: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        insert into delivery_dead_letters (
            id, event_id, endpoint_id, endpoint_url, idempotency_key, final_status,
            last_error, trace_id, payload_json, created_at
        )
        values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        on conflict do nothing
        "#,
    )
    .bind(format!("dead_{}", Uuid::new_v4()))
    .bind(&envelope.event_id)
    .bind(&endpoint.id)
    .bind(&endpoint.url)
    .bind(idempotency_key)
    .bind("dead_letter")
    .bind(last_error)
    .bind(&envelope.trace_id)
    .bind(sqlx::types::Json(envelope.payload.clone()))
    .bind(Utc::now())
    .execute(pool)
    .await?;
    Ok(())
}

fn sign(secret: &str, timestamp: &str, raw_body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("valid secret");
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(raw_body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::sign;

    #[test]
    fn signature_is_deterministic() {
        let left = sign("secret", "1711520000", br#"{"event_id":"evt"}"#);
        let right = sign("secret", "1711520000", br#"{"event_id":"evt"}"#);
        assert_eq!(left, right);
    }
}
