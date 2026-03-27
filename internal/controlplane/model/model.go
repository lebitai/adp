package model

import "time"

type App struct {
	ID                 string    `json:"id"`
	TenantID           string    `json:"tenant_id"`
	WorkspaceID        string    `json:"workspace_id"`
	Name               string    `json:"name"`
	Slug               string    `json:"slug"`
	DefaultAssistantID string    `json:"default_assistant_id,omitempty"`
	CreatedAt          time.Time `json:"created_at"`
	UpdatedAt          time.Time `json:"updated_at"`
}

type Assistant struct {
	ID             string    `json:"id"`
	AppID          string    `json:"app_id"`
	Name           string    `json:"name"`
	Description    string    `json:"description"`
	AllowedToolIDs []string  `json:"allowed_tool_ids"`
	ModelRoute     string    `json:"model_route"`
	CreatedAt      time.Time `json:"created_at"`
	UpdatedAt      time.Time `json:"updated_at"`
}

type AssistantVersion struct {
	ID            string    `json:"id"`
	AssistantID   string    `json:"assistant_id"`
	Version       string    `json:"version"`
	Prompt        string    `json:"prompt"`
	WidgetPolicy  string    `json:"widget_policy"`
	HandoffPolicy string    `json:"handoff_policy"`
	CreatedAt     time.Time `json:"created_at"`
}

type AssistantRelease struct {
	ID             string    `json:"id"`
	AssistantID    string    `json:"assistant_id"`
	VersionID      string    `json:"version_id"`
	ChannelProfile string    `json:"channel_profile"`
	ReleaseNotes   string    `json:"release_notes"`
	CreatedAt      time.Time `json:"created_at"`
}

type ToolDefinition struct {
	ID               string `json:"id"`
	Name             string `json:"name"`
	Description      string `json:"description"`
	Transport        string `json:"transport"`
	Endpoint         string `json:"endpoint"`
	InputSchemaJSON  string `json:"input_schema"`
	OutputSchemaJSON string `json:"output_schema"`
	AuthScope        string `json:"auth_scope"`
	TimeoutMS        int    `json:"timeout_ms"`
	AuditPolicy      string `json:"audit_policy"`
	RedactionPolicy  string `json:"redaction_policy"`
}

type ToolBinding struct {
	ID          string `json:"id"`
	AppID       string `json:"app_id"`
	AssistantID string `json:"assistant_id"`
	ToolID      string `json:"tool_id"`
	Mode        string `json:"mode"`
}

type WebhookEndpoint struct {
	ID            string `json:"id"`
	AppID         string `json:"app_id"`
	URL           string `json:"url"`
	SigningSecret string `json:"signing_secret,omitempty"`
	Status        string `json:"status"`
}

type RunView struct {
	ID          string    `json:"id"`
	AppID       string    `json:"app_id"`
	AssistantID string    `json:"assistant_id"`
	Status      string    `json:"status"`
	TraceID     string    `json:"trace_id"`
	CreatedAt   time.Time `json:"created_at"`
}

type AuditLog struct {
	ID        string    `json:"id"`
	Actor     string    `json:"actor"`
	Action    string    `json:"action"`
	Target    string    `json:"target"`
	TraceID   string    `json:"trace_id"`
	CreatedAt time.Time `json:"created_at"`
}
