package store

import (
	"context"
	"encoding/json"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/lebitai/agent/internal/controlplane/model"
)

type PostgresStore struct {
	pool *pgxpool.Pool
}

func NewPostgresStore(ctx context.Context, databaseURL string) (*PostgresStore, error) {
	pool, err := pgxpool.New(ctx, databaseURL)
	if err != nil {
		return nil, err
	}
	if err := pool.Ping(ctx); err != nil {
		pool.Close()
		return nil, err
	}
	return &PostgresStore{pool: pool}, nil
}

func (s *PostgresStore) SaveApp(app model.App) (model.App, error) {
	ctx := context.Background()
	if _, err := s.pool.Exec(ctx,
		`insert into tenants (id, name) values ($1, $1) on conflict (id) do nothing`,
		app.TenantID,
	); err != nil {
		return model.App{}, err
	}
	if _, err := s.pool.Exec(ctx,
		`insert into workspaces (id, tenant_id, name) values ($1, $2, $1) on conflict (id) do nothing`,
		app.WorkspaceID,
		app.TenantID,
	); err != nil {
		return model.App{}, err
	}
	if _, err := s.pool.Exec(ctx, `
		insert into apps (id, tenant_id, workspace_id, name, slug, default_assistant_id, created_at, updated_at)
		values ($1, $2, $3, $4, $5, $6, $7, $8)
		on conflict (id) do update set
			name = excluded.name,
			slug = excluded.slug,
			default_assistant_id = excluded.default_assistant_id,
			updated_at = excluded.updated_at
	`,
		app.ID, app.TenantID, app.WorkspaceID, app.Name, app.Slug, nullable(app.DefaultAssistantID), app.CreatedAt, app.UpdatedAt,
	); err != nil {
		return model.App{}, err
	}
	if err := s.insertAuditLog(ctx, "system", "create_app", app.ID, ""); err != nil {
		return model.App{}, err
	}
	return app, nil
}

func (s *PostgresStore) GetApp(id string) (model.App, error) {
	var app model.App
	err := s.pool.QueryRow(context.Background(), `
		select id, tenant_id, workspace_id, name, slug, coalesce(default_assistant_id, ''), created_at, updated_at
		from apps where id = $1
	`, id).Scan(
		&app.ID, &app.TenantID, &app.WorkspaceID, &app.Name, &app.Slug, &app.DefaultAssistantID, &app.CreatedAt, &app.UpdatedAt,
	)
	if err != nil {
		return model.App{}, ErrNotFound
	}
	return app, nil
}

func (s *PostgresStore) SaveAssistant(assistant model.Assistant) (model.Assistant, error) {
	ctx := context.Background()
	encoded, _ := json.Marshal(assistant.AllowedToolIDs)
	if _, err := s.pool.Exec(ctx, `
		insert into assistants (id, app_id, name, description, model_route, allowed_tool_ids, created_at, updated_at)
		values ($1, $2, $3, $4, $5, $6::jsonb, $7, $8)
		on conflict (id) do update set
			name = excluded.name,
			description = excluded.description,
			model_route = excluded.model_route,
			allowed_tool_ids = excluded.allowed_tool_ids,
			updated_at = excluded.updated_at
	`,
		assistant.ID, assistant.AppID, assistant.Name, assistant.Description, assistant.ModelRoute, string(encoded), assistant.CreatedAt, assistant.UpdatedAt,
	); err != nil {
		return model.Assistant{}, err
	}
	if err := s.insertAuditLog(ctx, "system", "create_assistant", assistant.ID, ""); err != nil {
		return model.Assistant{}, err
	}
	return assistant, nil
}

func (s *PostgresStore) SaveVersion(version model.AssistantVersion) (model.AssistantVersion, error) {
	ctx := context.Background()
	if _, err := s.pool.Exec(ctx, `
		insert into assistant_versions (id, assistant_id, version, prompt, widget_policy, handoff_policy, created_at)
		values ($1, $2, $3, $4, $5, $6, $7)
		on conflict (id) do update set
			version = excluded.version,
			prompt = excluded.prompt,
			widget_policy = excluded.widget_policy,
			handoff_policy = excluded.handoff_policy
	`,
		version.ID, version.AssistantID, version.Version, version.Prompt, version.WidgetPolicy, version.HandoffPolicy, version.CreatedAt,
	); err != nil {
		return model.AssistantVersion{}, err
	}
	if err := s.insertAuditLog(ctx, "system", "create_assistant_version", version.ID, ""); err != nil {
		return model.AssistantVersion{}, err
	}
	return version, nil
}

func (s *PostgresStore) SaveRelease(release model.AssistantRelease) (model.AssistantRelease, error) {
	ctx := context.Background()
	if _, err := s.pool.Exec(ctx, `
		insert into assistant_releases (id, assistant_id, version_id, channel_profile, release_notes, created_at)
		values ($1, $2, $3, $4, $5, $6)
		on conflict (id) do update set
			channel_profile = excluded.channel_profile,
			release_notes = excluded.release_notes
	`,
		release.ID, release.AssistantID, release.VersionID, release.ChannelProfile, release.ReleaseNotes, release.CreatedAt,
	); err != nil {
		return model.AssistantRelease{}, err
	}
	if err := s.insertAuditLog(ctx, "system", "create_assistant_release", release.ID, ""); err != nil {
		return model.AssistantRelease{}, err
	}
	return release, nil
}

func (s *PostgresStore) SaveTool(tool model.ToolDefinition) (model.ToolDefinition, error) {
	ctx := context.Background()
	if _, err := s.pool.Exec(ctx, `
		insert into tool_definitions (id, name, description, transport, endpoint, input_schema_json, output_schema_json, auth_scope, timeout_ms, audit_policy, redaction_policy)
		values ($1, $2, $3, $4, $5, $6::jsonb, $7::jsonb, $8, $9, $10, $11)
		on conflict (id) do update set
			name = excluded.name,
			description = excluded.description,
			transport = excluded.transport,
			endpoint = excluded.endpoint,
			input_schema_json = excluded.input_schema_json,
			output_schema_json = excluded.output_schema_json,
			auth_scope = excluded.auth_scope,
			timeout_ms = excluded.timeout_ms,
			audit_policy = excluded.audit_policy,
			redaction_policy = excluded.redaction_policy
	`,
		tool.ID, tool.Name, tool.Description, tool.Transport, tool.Endpoint, tool.InputSchemaJSON, tool.OutputSchemaJSON, tool.AuthScope, tool.TimeoutMS, tool.AuditPolicy, tool.RedactionPolicy,
	); err != nil {
		return model.ToolDefinition{}, err
	}
	if err := s.insertAuditLog(ctx, "system", "create_tool_definition", tool.ID, ""); err != nil {
		return model.ToolDefinition{}, err
	}
	return tool, nil
}

func (s *PostgresStore) SaveBinding(binding model.ToolBinding) (model.ToolBinding, error) {
	ctx := context.Background()
	if _, err := s.pool.Exec(ctx, `
		insert into tool_bindings (id, app_id, assistant_id, tool_id, mode)
		values ($1, $2, $3, $4, $5)
		on conflict (id) do update set
			mode = excluded.mode
	`,
		binding.ID, binding.AppID, binding.AssistantID, binding.ToolID, binding.Mode,
	); err != nil {
		return model.ToolBinding{}, err
	}
	if err := s.insertAuditLog(ctx, "system", "create_tool_binding", binding.ID, ""); err != nil {
		return model.ToolBinding{}, err
	}
	return binding, nil
}

func (s *PostgresStore) SaveWebhook(webhook model.WebhookEndpoint) (model.WebhookEndpoint, error) {
	ctx := context.Background()
	if _, err := s.pool.Exec(ctx, `
		insert into webhook_endpoints (id, app_id, url, signing_secret, status, created_at)
		values ($1, $2, $3, $4, $5, $6)
		on conflict (id) do update set
			url = excluded.url,
			signing_secret = excluded.signing_secret,
			status = excluded.status
	`,
		webhook.ID, webhook.AppID, webhook.URL, webhook.SigningSecret, webhook.Status, time.Now().UTC(),
	); err != nil {
		return model.WebhookEndpoint{}, err
	}
	if err := s.insertAuditLog(ctx, "system", "create_webhook_endpoint", webhook.ID, ""); err != nil {
		return model.WebhookEndpoint{}, err
	}
	return webhook, nil
}

func (s *PostgresStore) ListRuns() ([]model.RunView, error) {
	rows, err := s.pool.Query(context.Background(), `
		select r.id, s.app, s.assistant, r.status, r.trace_id, r.started_at
		from runs r
		join sessions s on s.id = r.session_id
		order by r.started_at desc
		limit 100
	`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()

	items := make([]model.RunView, 0)
	for rows.Next() {
		var item model.RunView
		if err := rows.Scan(&item.ID, &item.AppID, &item.AssistantID, &item.Status, &item.TraceID, &item.CreatedAt); err == nil {
			items = append(items, item)
		}
	}
	return items, nil
}

func (s *PostgresStore) ListAuditLogs() ([]model.AuditLog, error) {
	rows, err := s.pool.Query(context.Background(), `
		select id, actor, action, target, trace_id, created_at
		from audit_logs
		order by created_at desc
		limit 100
	`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()

	items := make([]model.AuditLog, 0)
	for rows.Next() {
		var item model.AuditLog
		if err := rows.Scan(&item.ID, &item.Actor, &item.Action, &item.Target, &item.TraceID, &item.CreatedAt); err == nil {
			items = append(items, item)
		}
	}
	return items, nil
}

func (s *PostgresStore) Close() error {
	s.pool.Close()
	return nil
}

func (s *PostgresStore) insertAuditLog(ctx context.Context, actor, action, target, traceID string) error {
	_, err := s.pool.Exec(ctx, `
		insert into audit_logs (id, actor, action, target, trace_id, created_at)
		values ($1, $2, $3, $4, $5, $6)
	`,
		time.Now().UTC().Format("audit_20060102150405.000000000"), actor, action, target, traceID, time.Now().UTC(),
	)
	return err
}

func nullable(value string) any {
	if value == "" {
		return nil
	}
	return value
}
