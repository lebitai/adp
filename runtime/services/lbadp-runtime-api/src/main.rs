use std::{env, net::SocketAddr};

use adp_contracts::{
    AppendMessageRequest, CreateSessionRequest, Message, MessageType, Run, RunEvent, RunStatus,
    Session,
};
use async_nats::Client;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use tower_http::trace::TraceLayer;
use tracing::{error, info};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    pool: PgPool,
    nats_client: Client,
    run_events_subject: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("lbadp_runtime_api=debug,tower_http=info")
        .init();

    let database_url = env::var("RUNTIME_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://lebitadp:lebitadp@localhost:5432/lebitadp".to_string());
    let nats_url = env::var("NATS_URL").unwrap_or_else(|_| "nats://localhost:4222".to_string());
    let run_events_subject = env::var("LBADP_NATS_SUBJECT_RUN_EVENTS")
        .unwrap_or_else(|_| "lbadp.run_events".to_string());
    let addr = env::var("RUNTIME_API_LISTEN_ADDR").unwrap_or_else(|_| "127.0.0.1:8081".to_string());

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .expect("runtime database connection");
    let nats_client = async_nats::connect(&nats_url)
        .await
        .expect("nats connection");

    let state = AppState {
        pool,
        nats_client,
        run_events_subject,
    };

    let app = Router::new()
        .route("/healthz", get(health))
        .route("/v1/sessions", post(create_session))
        .route(
            "/v1/sessions/:id/messages",
            post(append_message).get(list_messages),
        )
        .route("/v1/runs/:id", get(get_run))
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = addr.parse().expect("valid runtime address");
    info!(%addr, "runtime api listening");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok", "service": "lbadp-runtime-api" }))
}

async fn create_session(
    State(state): State<AppState>,
    Json(payload): Json<CreateSessionRequest>,
) -> impl IntoResponse {
    let session = Session {
        id: format!("session_{}", Uuid::new_v4()),
        tenant: payload.tenant,
        app: payload.app,
        assistant: payload.assistant,
        user_ref: payload.user_ref,
        session_ref: payload.session_ref,
        channel: payload.channel,
        trace_id: payload.trace_id,
        status: RunStatus::Queued,
        created_at: Utc::now(),
    };

    let query = sqlx::query(
        r#"
        insert into sessions (id, tenant, app, assistant, user_ref, session_ref, channel, trace_id, status, created_at)
        values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#,
    )
    .bind(&session.id)
    .bind(&session.tenant)
    .bind(&session.app)
    .bind(&session.assistant)
    .bind(&session.user_ref)
    .bind(&session.session_ref)
    .bind(&session.channel)
    .bind(&session.trace_id)
    .bind(run_status_value(session.status))
    .bind(session.created_at);

    if let Err(err) = query.execute(&state.pool).await {
        error!(?err, "failed to create session");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "failed to create session" })),
        )
            .into_response();
    }

    (StatusCode::CREATED, Json(session)).into_response()
}

async fn append_message(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<AppendMessageRequest>,
) -> impl IntoResponse {
    let session = match fetch_session(&state.pool, &session_id).await {
        Ok(Some(session)) => session,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "session not found" })),
            )
                .into_response()
        }
        Err(err) => {
            error!(?err, "failed to load session");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to load session" })),
            )
                .into_response();
        }
    };

    let run = Run {
        id: format!("run_{}", Uuid::new_v4()),
        session_id: session_id.clone(),
        status: RunStatus::Running,
        trace_id: payload.trace_id.clone(),
        current_step: "lbadp-model-gateway".to_string(),
        error_code: None,
        error_message: None,
        started_at: Utc::now(),
        finished_at: None,
    };

    let user_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session_id.clone(),
        run_id: run.id.clone(),
        role: "user".to_string(),
        message_type: MessageType::Text,
        text: payload.message.clone(),
        payload: payload.context_delta.clone(),
        created_at: Utc::now(),
    };
    let progress_message = Message {
        id: format!("msg_{}", Uuid::new_v4()),
        session_id: session_id.clone(),
        run_id: run.id.clone(),
        role: "assistant".to_string(),
        message_type: MessageType::Progress,
        text: "Run accepted and queued for execution".to_string(),
        payload: serde_json::json!({ "step": "lbadp-model-gateway" }),
        created_at: Utc::now(),
    };
    let event = RunEvent {
        id: format!("event_{}", Uuid::new_v4()),
        event_type: "run.started".to_string(),
        tenant: session.tenant,
        app: session.app,
        assistant: session.assistant,
        session_id: session_id.clone(),
        run_id: run.id.clone(),
        trace_id: run.trace_id.clone(),
        payload: serde_json::json!({
            "current_step": run.current_step,
            "message_id": progress_message.id,
        }),
        created_at: Utc::now(),
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(err) => {
            error!(?err, "failed to start runtime transaction");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to start transaction" })),
            )
                .into_response();
        }
    };

    let result = async {
        sqlx::query("update sessions set status = $1 where id = $2")
            .bind(run_status_value(RunStatus::Running))
            .bind(&session_id)
            .execute(&mut *tx)
            .await?;

        sqlx::query(
            r#"
            insert into runs (id, session_id, status, trace_id, current_step, error_code, error_message, started_at, finished_at)
            values ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            "#,
        )
        .bind(&run.id)
        .bind(&run.session_id)
        .bind(run_status_value(run.status))
        .bind(&run.trace_id)
        .bind(&run.current_step)
        .bind(run.error_code.as_deref())
        .bind(run.error_message.as_deref())
        .bind(run.started_at)
        .bind(run.finished_at)
        .execute(&mut *tx)
        .await?;

        insert_message(&mut tx, &user_message).await?;
        insert_message(&mut tx, &progress_message).await?;

        sqlx::query(
            r#"
            insert into run_events (id, run_id, event_type, trace_id, payload_json, created_at)
            values ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(&event.id)
        .bind(&event.run_id)
        .bind(&event.event_type)
        .bind(&event.trace_id)
        .bind(sqlx::types::Json(event.payload.clone()))
        .bind(event.created_at)
        .execute(&mut *tx)
        .await?;

        Ok::<(), sqlx::Error>(())
    }
    .await;

    if let Err(err) = result {
        let _ = tx.rollback().await;
        error!(?err, "failed to append message");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "failed to append message" })),
        )
            .into_response();
    }

    if let Err(err) = tx.commit().await {
        error!(?err, "failed to commit runtime transaction");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "failed to commit message" })),
        )
            .into_response();
    }

    match serde_json::to_vec(&event) {
        Ok(bytes) => {
            if let Err(err) = state
                .nats_client
                .publish(state.run_events_subject.clone(), bytes.into())
                .await
            {
                error!(?err, "failed to publish run event");
            }
        }
        Err(err) => {
            error!(?err, "failed to serialize run event");
        }
    }

    (StatusCode::ACCEPTED, Json(run)).into_response()
}

async fn get_run(Path(id): Path<String>, State(state): State<AppState>) -> impl IntoResponse {
    let query = sqlx::query(
        r#"
        select id, session_id, status, trace_id, current_step, error_code, error_message, started_at, finished_at
        from runs where id = $1
        "#,
    )
    .bind(id);

    match query.fetch_optional(&state.pool).await {
        Ok(Some(row)) => {
            let run = Run {
                id: row.get("id"),
                session_id: row.get("session_id"),
                status: parse_run_status(row.get::<String, _>("status")),
                trace_id: row.get("trace_id"),
                current_step: row.get("current_step"),
                error_code: row.get("error_code"),
                error_message: row.get("error_message"),
                started_at: row.get("started_at"),
                finished_at: row.get("finished_at"),
            };
            (StatusCode::OK, Json(run)).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "run not found" })),
        )
            .into_response(),
        Err(err) => {
            error!(?err, "failed to query run");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to query run" })),
            )
                .into_response()
        }
    }
}

async fn list_messages(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let query = sqlx::query(
        r#"
        select id, session_id, run_id, role, message_type, text, payload_json, created_at
        from messages
        where session_id = $1
        order by created_at asc
        "#,
    )
    .bind(session_id);

    match query.fetch_all(&state.pool).await {
        Ok(rows) => {
            let items = rows
                .into_iter()
                .map(|row| Message {
                    id: row.get("id"),
                    session_id: row.get("session_id"),
                    run_id: row.get("run_id"),
                    role: row.get("role"),
                    message_type: parse_message_type(row.get::<String, _>("message_type")),
                    text: row.get("text"),
                    payload: row
                        .get::<sqlx::types::Json<serde_json::Value>, _>("payload_json")
                        .0,
                    created_at: row.get("created_at"),
                })
                .collect::<Vec<_>>();
            (StatusCode::OK, Json(serde_json::json!({ "items": items }))).into_response()
        }
        Err(err) => {
            error!(?err, "failed to query messages");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "failed to query messages" })),
            )
                .into_response()
        }
    }
}

async fn fetch_session(pool: &PgPool, session_id: &str) -> Result<Option<Session>, sqlx::Error> {
    let query = sqlx::query(
        r#"
        select id, tenant, app, assistant, user_ref, session_ref, channel, trace_id, status, created_at
        from sessions where id = $1
        "#,
    )
    .bind(session_id);

    let row = query.fetch_optional(pool).await?;
    Ok(row.map(|row| Session {
        id: row.get("id"),
        tenant: row.get("tenant"),
        app: row.get("app"),
        assistant: row.get("assistant"),
        user_ref: row.get("user_ref"),
        session_ref: row.get("session_ref"),
        channel: row.get("channel"),
        trace_id: row.get("trace_id"),
        status: parse_run_status(row.get::<String, _>("status")),
        created_at: row.get("created_at"),
    }))
}

async fn insert_message(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    message: &Message,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        insert into messages (id, session_id, run_id, role, message_type, text, payload_json, created_at)
        values ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(&message.id)
    .bind(&message.session_id)
    .bind(&message.run_id)
    .bind(&message.role)
    .bind(message_type_value(message.message_type))
    .bind(&message.text)
    .bind(sqlx::types::Json(message.payload.clone()))
    .bind(message.created_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn run_status_value(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Queued => "queued",
        RunStatus::Running => "running",
        RunStatus::WaitingUser => "waiting_user",
        RunStatus::WaitingTool => "waiting_tool",
        RunStatus::WaitingHandoff => "waiting_handoff",
        RunStatus::Completed => "completed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
    }
}

fn parse_run_status(value: String) -> RunStatus {
    match value.as_str() {
        "queued" => RunStatus::Queued,
        "running" => RunStatus::Running,
        "waiting_user" => RunStatus::WaitingUser,
        "waiting_tool" => RunStatus::WaitingTool,
        "waiting_handoff" => RunStatus::WaitingHandoff,
        "completed" => RunStatus::Completed,
        "failed" => RunStatus::Failed,
        "cancelled" => RunStatus::Cancelled,
        _ => RunStatus::Failed,
    }
}

fn message_type_value(value: MessageType) -> &'static str {
    match value {
        MessageType::Text => "text",
        MessageType::RichContent => "rich_content",
        MessageType::Widget => "widget",
        MessageType::Progress => "progress",
        MessageType::HandoffNotice => "handoff_notice",
        MessageType::Error => "error",
    }
}

fn parse_message_type(value: String) -> MessageType {
    match value.as_str() {
        "text" => MessageType::Text,
        "rich_content" => MessageType::RichContent,
        "widget" => MessageType::Widget,
        "progress" => MessageType::Progress,
        "handoff_notice" => MessageType::HandoffNotice,
        "error" => MessageType::Error,
        _ => MessageType::Error,
    }
}

#[allow(dead_code)]
fn _parse_time(value: DateTime<Utc>) -> DateTime<Utc> {
    value
}
