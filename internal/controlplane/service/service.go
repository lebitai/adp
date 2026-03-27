package service

import (
	"context"
	"fmt"
	"time"

	"github.com/lebitai/agent/internal/controlplane/model"
	"github.com/lebitai/agent/internal/controlplane/store"
)

type Store interface {
	SaveApp(app model.App) (model.App, error)
	GetApp(id string) (model.App, error)
	SaveAssistant(assistant model.Assistant) (model.Assistant, error)
	SaveVersion(version model.AssistantVersion) (model.AssistantVersion, error)
	SaveRelease(release model.AssistantRelease) (model.AssistantRelease, error)
	SaveTool(tool model.ToolDefinition) (model.ToolDefinition, error)
	SaveBinding(binding model.ToolBinding) (model.ToolBinding, error)
	SaveWebhook(webhook model.WebhookEndpoint) (model.WebhookEndpoint, error)
	ListRuns() ([]model.RunView, error)
	ListAuditLogs() ([]model.AuditLog, error)
}

type Service struct {
	store Store
}

func New(store Store) *Service {
	return &Service{store: store}
}

type CreateAppInput struct {
	TenantID    string `json:"tenant_id"`
	WorkspaceID string `json:"workspace_id"`
	Name        string `json:"name"`
	Slug        string `json:"slug"`
}

type CreateAssistantInput struct {
	AppID          string   `json:"app_id"`
	Name           string   `json:"name"`
	Description    string   `json:"description"`
	AllowedToolIDs []string `json:"allowed_tool_ids"`
	ModelRoute     string   `json:"model_route"`
}

type CreateVersionInput struct {
	AssistantID   string `json:"assistant_id"`
	Version       string `json:"version"`
	Prompt        string `json:"prompt"`
	WidgetPolicy  string `json:"widget_policy"`
	HandoffPolicy string `json:"handoff_policy"`
}

type CreateReleaseInput struct {
	AssistantID    string `json:"assistant_id"`
	VersionID      string `json:"version_id"`
	ChannelProfile string `json:"channel_profile"`
	ReleaseNotes   string `json:"release_notes"`
}

type CreateToolInput struct {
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

type CreateBindingInput struct {
	AppID       string `json:"app_id"`
	AssistantID string `json:"assistant_id"`
	ToolID      string `json:"tool_id"`
	Mode        string `json:"mode"`
}

type CreateWebhookInput struct {
	AppID         string `json:"app_id"`
	URL           string `json:"url"`
	SigningSecret string `json:"signing_secret"`
}

func (s *Service) CreateApp(_ context.Context, input CreateAppInput) (model.App, error) {
	now := time.Now().UTC()
	app := model.App{
		ID:          makeID("app"),
		TenantID:    input.TenantID,
		WorkspaceID: input.WorkspaceID,
		Name:        input.Name,
		Slug:        input.Slug,
		CreatedAt:   now,
		UpdatedAt:   now,
	}
	return s.store.SaveApp(app)
}

func (s *Service) GetApp(_ context.Context, id string) (model.App, error) {
	return s.store.GetApp(id)
}

func (s *Service) CreateAssistant(_ context.Context, input CreateAssistantInput) (model.Assistant, error) {
	now := time.Now().UTC()
	assistant := model.Assistant{
		ID:             makeID("ast"),
		AppID:          input.AppID,
		Name:           input.Name,
		Description:    input.Description,
		AllowedToolIDs: input.AllowedToolIDs,
		ModelRoute:     input.ModelRoute,
		CreatedAt:      now,
		UpdatedAt:      now,
	}
	return s.store.SaveAssistant(assistant)
}

func (s *Service) CreateVersion(_ context.Context, input CreateVersionInput) (model.AssistantVersion, error) {
	version := model.AssistantVersion{
		ID:            makeID("ver"),
		AssistantID:   input.AssistantID,
		Version:       input.Version,
		Prompt:        input.Prompt,
		WidgetPolicy:  input.WidgetPolicy,
		HandoffPolicy: input.HandoffPolicy,
		CreatedAt:     time.Now().UTC(),
	}
	return s.store.SaveVersion(version)
}

func (s *Service) CreateRelease(_ context.Context, input CreateReleaseInput) (model.AssistantRelease, error) {
	release := model.AssistantRelease{
		ID:             makeID("rel"),
		AssistantID:    input.AssistantID,
		VersionID:      input.VersionID,
		ChannelProfile: input.ChannelProfile,
		ReleaseNotes:   input.ReleaseNotes,
		CreatedAt:      time.Now().UTC(),
	}
	return s.store.SaveRelease(release)
}

func (s *Service) CreateTool(_ context.Context, input CreateToolInput) (model.ToolDefinition, error) {
	tool := model.ToolDefinition{
		ID:               makeID("tool"),
		Name:             input.Name,
		Description:      input.Description,
		Transport:        input.Transport,
		Endpoint:         input.Endpoint,
		InputSchemaJSON:  input.InputSchemaJSON,
		OutputSchemaJSON: input.OutputSchemaJSON,
		AuthScope:        input.AuthScope,
		TimeoutMS:        input.TimeoutMS,
		AuditPolicy:      input.AuditPolicy,
		RedactionPolicy:  input.RedactionPolicy,
	}
	return s.store.SaveTool(tool)
}

func (s *Service) CreateBinding(_ context.Context, input CreateBindingInput) (model.ToolBinding, error) {
	binding := model.ToolBinding{
		ID:          makeID("bind"),
		AppID:       input.AppID,
		AssistantID: input.AssistantID,
		ToolID:      input.ToolID,
		Mode:        input.Mode,
	}
	return s.store.SaveBinding(binding)
}

func (s *Service) CreateWebhook(_ context.Context, input CreateWebhookInput) (model.WebhookEndpoint, error) {
	webhook := model.WebhookEndpoint{
		ID:            makeID("wh"),
		AppID:         input.AppID,
		URL:           input.URL,
		SigningSecret: input.SigningSecret,
		Status:        "active",
	}
	return s.store.SaveWebhook(webhook)
}

func (s *Service) ListRuns(_ context.Context) ([]model.RunView, error) {
	return s.store.ListRuns()
}

func (s *Service) ListAuditLogs(_ context.Context) ([]model.AuditLog, error) {
	return s.store.ListAuditLogs()
}

func makeID(prefix string) string {
	return fmt.Sprintf("%s_%d", prefix, time.Now().UnixNano())
}

func IsNotFound(err error) bool {
	return err == store.ErrNotFound
}
