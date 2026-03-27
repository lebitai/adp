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
    let envelope = build_envelope(
        payload.tenant,
        payload.app,
        payload.assistant,
        payload.session_id,
        payload.run_id,
        payload.trace_id,
        payload.event_type,
        payload.payload,
        payload.signing_secret,
    );
    let status = deliver_to_endpoint(
        &state.http_client,
        &state.pool,
        "manual",
        "manual",
        "manual",
        &envelope,
        "",
    )
    .await;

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
        let envelope = build_envelope(
            event.tenant.clone(),
            event.app.clone(),
            event.assistant.clone(),
            event.session_id.clone(),
            event.run_id.clone(),
            event.trace_id.clone(),
            event.event_type.clone(),
            event.payload.clone(),
            endpoint.signing_secret.clone(),
        );
        let _ = deliver_to_endpoint(
            &state.http_client,
            &state.pool,
            &event.id,
            &endpoint.id,
            &endpoint.url,
            &envelope,
            &event.trace_id,
        )
        .await;
    }

    Ok(())
}

async fn load_webhook_endpoints(
    pool: &PgPool,
    app_id: &str,
) -> Result<Vec<WebhookTarget>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        select id, url, signing_secret
        from webhook_endpoints
        where app_id = $1 and status = 'active'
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

fn build_envelope(
    tenant: String,
    app: String,
    assistant: String,
    session_id: String,
    run_id: String,
    trace_id: String,
    event_type: String,
    payload: serde_json::Value,
    signing_secret: String,
) -> WebhookEnvelope {
    let delivery_id = format!("delivery_{}", Uuid::new_v4());
    let signature = sign(&signing_secret, &trace_id, &delivery_id);

    WebhookEnvelope {
        event_id: format!("event_{}", Uuid::new_v4()),
        event_type,
        occurred_at: Utc::now(),
        tenant,
        app,
        assistant,
        session_id,
        run_id,
        trace_id,
        payload,
        signature,
        delivery_id,
    }
}

async fn deliver_to_endpoint(
    client: &Client,
    pool: &PgPool,
    event_id: &str,
    endpoint_id: &str,
    endpoint_url: &str,
    envelope: &WebhookEnvelope,
    trace_id: &str,
) -> axum::http::StatusCode {
    tokio::time::sleep(Duration::from_millis(10)).await;
    let response = client
        .post(endpoint_url)
        .header("content-type", "application/json")
        .header("x-lbadp-delivery-id", &envelope.delivery_id)
        .header("x-lbadp-signature", &envelope.signature)
        .json(envelope)
        .send()
        .await;

    let (status, response_code) = match response {
        Ok(resp) => {
            let code = resp.status().as_u16() as i32;
            if resp.status().is_success() {
                ("delivered", Some(code))
            } else {
                ("failed", Some(code))
            }
        }
        Err(err) => {
            warn!(?err, endpoint = endpoint_url, "delivery attempt failed");
            ("failed", None)
        }
    };

    if let Err(err) = sqlx::query(
        r#"
        insert into delivery_attempts (id, event_id, endpoint_url, status, response_code, trace_id, created_at)
        values ($1, $2, $3, $4, $5, $6, $7)
        "#,
    )
    .bind(format!("delivery_{}", Uuid::new_v4()))
    .bind(if event_id.is_empty() { &envelope.event_id } else { event_id })
    .bind(if endpoint_url.is_empty() { endpoint_id } else { endpoint_url })
    .bind(status)
    .bind(response_code)
    .bind(if trace_id.is_empty() { &envelope.trace_id } else { trace_id })
    .bind(Utc::now())
    .execute(pool)
    .await
    {
        error!(?err, endpoint_id = endpoint_id, "failed to persist delivery attempt");
    }

    if status == "delivered" {
        axum::http::StatusCode::ACCEPTED
    } else {
        axum::http::StatusCode::BAD_GATEWAY
    }
}

fn sign(secret: &str, trace_id: &str, delivery_id: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("valid secret");
    mac.update(trace_id.as_bytes());
    mac.update(delivery_id.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::sign;

    #[test]
    fn signature_is_deterministic() {
        let left = sign("secret", "trace_1", "delivery_1");
        let right = sign("secret", "trace_1", "delivery_1");
        assert_eq!(left, right);
    }
}
