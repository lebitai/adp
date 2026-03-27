create table if not exists tenants (
  id text primary key,
  name text not null,
  created_at timestamptz not null default now()
);

create table if not exists workspaces (
  id text primary key,
  tenant_id text not null references tenants(id),
  name text not null,
  created_at timestamptz not null default now()
);

create table if not exists apps (
  id text primary key,
  tenant_id text not null references tenants(id),
  workspace_id text not null references workspaces(id),
  name text not null,
  slug text not null unique,
  default_assistant_id text,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create table if not exists assistants (
  id text primary key,
  app_id text not null references apps(id),
  name text not null,
  description text not null,
  model_route text not null,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create table if not exists assistant_versions (
  id text primary key,
  assistant_id text not null references assistants(id),
  version text not null,
  prompt text not null,
  widget_policy text not null,
  handoff_policy text not null,
  created_at timestamptz not null default now()
);

create table if not exists assistant_releases (
  id text primary key,
  assistant_id text not null references assistants(id),
  version_id text not null references assistant_versions(id),
  channel_profile text not null,
  release_notes text not null,
  created_at timestamptz not null default now()
);

create table if not exists tool_definitions (
  id text primary key,
  name text not null unique,
  description text not null,
  transport text not null,
  endpoint text not null,
  input_schema_json jsonb not null,
  output_schema_json jsonb not null,
  auth_scope text not null,
  timeout_ms integer not null,
  audit_policy text not null,
  redaction_policy text not null
);

create table if not exists tool_bindings (
  id text primary key,
  app_id text not null references apps(id),
  assistant_id text not null references assistants(id),
  tool_id text not null references tool_definitions(id),
  mode text not null
);

create table if not exists webhook_endpoints (
  id text primary key,
  app_id text not null references apps(id),
  url text not null,
  signing_secret text not null,
  status text not null,
  created_at timestamptz not null default now()
);

create table if not exists channel_profiles (
  id text primary key,
  app_id text not null references apps(id),
  name text not null,
  config_json jsonb not null default '{}'::jsonb,
  created_at timestamptz not null default now()
);

create table if not exists policy_bundles (
  id text primary key,
  app_id text not null references apps(id),
  name text not null,
  config_json jsonb not null default '{}'::jsonb,
  created_at timestamptz not null default now()
);

alter table assistants add column if not exists allowed_tool_ids jsonb not null default '[]'::jsonb;

create table if not exists sessions (
  id text primary key,
  tenant text not null,
  app text not null,
  assistant text not null,
  user_ref text not null,
  session_ref text not null,
  channel text not null,
  trace_id text not null,
  status text not null,
  created_at timestamptz not null default now()
);

create table if not exists runs (
  id text primary key,
  session_id text not null references sessions(id),
  status text not null,
  trace_id text not null,
  current_step text not null,
  error_code text,
  error_message text,
  started_at timestamptz not null default now(),
  finished_at timestamptz
);

create table if not exists messages (
  id text primary key,
  session_id text not null references sessions(id),
  run_id text not null references runs(id),
  role text not null,
  message_type text not null,
  text text not null,
  payload_json jsonb not null default '{}'::jsonb,
  created_at timestamptz not null default now()
);

create table if not exists run_events (
  id text primary key,
  run_id text not null references runs(id),
  event_type text not null,
  trace_id text not null,
  payload_json jsonb not null default '{}'::jsonb,
  created_at timestamptz not null default now()
);

create table if not exists artifacts (
  id text primary key,
  run_id text not null references runs(id),
  object_key text not null,
  content_type text not null,
  created_at timestamptz not null default now()
);

create table if not exists tool_invocations (
  id text primary key,
  run_id text,
  tool_name text not null,
  transport text not null,
  status text not null,
  trace_id text not null,
  payload_json jsonb not null default '{}'::jsonb,
  created_at timestamptz not null default now()
);

create table if not exists delivery_attempts (
  id text primary key,
  event_id text not null,
  endpoint_id text,
  delivery_id text,
  idempotency_key text,
  attempt_number integer not null default 1,
  endpoint_url text not null,
  status text not null,
  response_code integer,
  response_body text,
  error_message text,
  trace_id text not null,
  created_at timestamptz not null default now()
);

create unique index if not exists delivery_attempts_idempotency_idx
  on delivery_attempts (idempotency_key, attempt_number);

create table if not exists delivery_dead_letters (
  id text primary key,
  event_id text not null,
  endpoint_id text,
  endpoint_url text not null,
  idempotency_key text not null,
  final_status text not null,
  last_error text,
  trace_id text not null,
  payload_json jsonb not null default '{}'::jsonb,
  created_at timestamptz not null default now()
);

create table if not exists audit_logs (
  id text primary key,
  actor text not null,
  action text not null,
  target text not null,
  trace_id text not null,
  created_at timestamptz not null default now()
);

create table if not exists handoff_requests (
  id text primary key,
  run_id text not null references runs(id),
  status text not null,
  payload_json jsonb not null default '{}'::jsonb,
  trace_id text not null,
  created_at timestamptz not null default now()
);
