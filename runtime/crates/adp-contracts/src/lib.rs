#![warn(clippy::all)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CreateSessionRequest {
    pub tenant: String,
    pub app: String,
    pub assistant: String,
    pub user_ref: String,
    pub session_ref: String,
    pub channel: String,
    pub trace_id: String,
    #[serde(default)]
    pub context: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Session {
    pub id: String,
    pub tenant: String,
    pub app: String,
    pub assistant: String,
    pub user_ref: String,
    pub session_ref: String,
    pub channel: String,
    pub trace_id: String,
    pub status: RunStatus,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AppendMessageRequest {
    pub trace_id: String,
    pub message: String,
    #[serde(default)]
    pub context_delta: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Message {
    pub id: String,
    pub session_id: String,
    pub run_id: String,
    pub role: String,
    pub message_type: MessageType,
    pub text: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Run {
    pub id: String,
    pub session_id: String,
    pub status: RunStatus,
    pub trace_id: String,
    pub current_step: String,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub transport: String,
    pub endpoint: String,
    pub input_schema: serde_json::Value,
    pub output_schema: serde_json::Value,
    pub auth_scope: String,
    pub timeout_ms: u64,
    pub audit_policy: String,
    pub redaction_policy: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolInvocationRequest {
    pub tool: ToolSpec,
    #[serde(default)]
    pub payload: serde_json::Value,
    pub trace_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolInvocationRecord {
    pub id: String,
    pub tool_name: String,
    pub transport: String,
    pub status: String,
    pub trace_id: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GatewayRequest {
    pub provider: String,
    pub prompt: String,
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    pub trace_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GatewayResponse {
    pub provider: String,
    pub finish_reason: String,
    pub text: String,
    #[serde(default)]
    pub tool_calls: Vec<NormalizedToolCall>,
    pub trace_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NormalizedToolCall {
    pub name: String,
    #[serde(default)]
    pub arguments: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WebhookEnvelope {
    pub event_id: String,
    pub event_type: String,
    pub occurred_at: DateTime<Utc>,
    pub tenant: String,
    pub app: String,
    pub assistant: String,
    pub session_id: String,
    pub run_id: String,
    pub trace_id: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    pub signature: String,
    pub delivery_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RunEvent {
    pub id: String,
    pub event_type: String,
    pub tenant: String,
    pub app: String,
    pub assistant: String,
    pub session_id: String,
    pub run_id: String,
    pub trace_id: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    WaitingUser,
    WaitingTool,
    WaitingHandoff,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MessageType {
    Text,
    RichContent,
    Widget,
    Progress,
    HandoffNotice,
    Error,
}
