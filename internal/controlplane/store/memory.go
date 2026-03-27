package store

import (
	"errors"
	"sync"
	"time"

	"github.com/lebitai/agent/internal/controlplane/model"
)

var ErrNotFound = errors.New("not found")

type MemoryStore struct {
	mu         sync.RWMutex
	apps       map[string]model.App
	assistants map[string]model.Assistant
	versions   map[string]model.AssistantVersion
	releases   map[string]model.AssistantRelease
	tools      map[string]model.ToolDefinition
	bindings   map[string]model.ToolBinding
	webhooks   map[string]model.WebhookEndpoint
	runs       []model.RunView
	auditLogs  []model.AuditLog
}

func NewMemoryStore() *MemoryStore {
	now := time.Now().UTC()
	return &MemoryStore{
		apps:       make(map[string]model.App),
		assistants: make(map[string]model.Assistant),
		versions:   make(map[string]model.AssistantVersion),
		releases:   make(map[string]model.AssistantRelease),
		tools:      make(map[string]model.ToolDefinition),
		bindings:   make(map[string]model.ToolBinding),
		webhooks:   make(map[string]model.WebhookEndpoint),
		runs: []model.RunView{
			{
				ID:          "run_demo",
				AppID:       "app_demo",
				AssistantID: "ast_demo",
				Status:      "completed",
				TraceID:     "trace_demo",
				CreatedAt:   now,
			},
		},
		auditLogs: []model.AuditLog{
			{
				ID:        "audit_demo",
				Actor:     "system",
				Action:    "bootstrap",
				Target:    "control-plane",
				TraceID:   "trace_demo",
				CreatedAt: now,
			},
		},
	}
}

func (s *MemoryStore) SaveApp(app model.App) (model.App, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.apps[app.ID] = app
	return app, nil
}

func (s *MemoryStore) GetApp(id string) (model.App, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	app, ok := s.apps[id]
	if !ok {
		return model.App{}, ErrNotFound
	}
	return app, nil
}

func (s *MemoryStore) SaveAssistant(assistant model.Assistant) (model.Assistant, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.assistants[assistant.ID] = assistant
	return assistant, nil
}

func (s *MemoryStore) SaveVersion(version model.AssistantVersion) (model.AssistantVersion, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.versions[version.ID] = version
	return version, nil
}

func (s *MemoryStore) SaveRelease(release model.AssistantRelease) (model.AssistantRelease, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.releases[release.ID] = release
	return release, nil
}

func (s *MemoryStore) SaveTool(tool model.ToolDefinition) (model.ToolDefinition, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.tools[tool.ID] = tool
	return tool, nil
}

func (s *MemoryStore) SaveBinding(binding model.ToolBinding) (model.ToolBinding, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.bindings[binding.ID] = binding
	return binding, nil
}

func (s *MemoryStore) SaveWebhook(webhook model.WebhookEndpoint) (model.WebhookEndpoint, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.webhooks[webhook.ID] = webhook
	return webhook, nil
}

func (s *MemoryStore) ListRuns() ([]model.RunView, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	out := make([]model.RunView, len(s.runs))
	copy(out, s.runs)
	return out, nil
}

func (s *MemoryStore) Close() error {
	return nil
}

func (s *MemoryStore) ListAuditLogs() ([]model.AuditLog, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()
	out := make([]model.AuditLog, len(s.auditLogs))
	copy(out, s.auditLogs)
	return out, nil
}
