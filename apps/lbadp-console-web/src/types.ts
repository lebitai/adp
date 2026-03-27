export type AppSummary = {
  id: string;
  name: string;
  slug: string;
};

export type RunSummary = {
  id: string;
  app_id: string;
  assistant_id: string;
  status: string;
  trace_id: string;
  created_at: string;
};

export type AuditLog = {
  id: string;
  actor: string;
  action: string;
  target: string;
  trace_id: string;
  created_at: string;
};

