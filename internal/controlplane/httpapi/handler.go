package httpapi

import (
	"encoding/json"
	"errors"
	"log/slog"
	"net/http"
	"strings"

	"github.com/lebitai/agent/internal/controlplane/service"
)

type Handler struct {
	service *service.Service
	logger  *slog.Logger
}

func New(svc *service.Service, logger *slog.Logger) *Handler {
	return &Handler{
		service: svc,
		logger:  logger,
	}
}

func (h *Handler) Routes() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("/healthz", h.handleHealth)
	mux.HandleFunc("/v1/apps", h.handleApps)
	mux.HandleFunc("/v1/apps/", h.handleAppSubtree)
	mux.HandleFunc("/v1/assistants", h.handleAssistants)
	mux.HandleFunc("/v1/assistants/", h.handleAssistantSubtree)
	mux.HandleFunc("/v1/tools", h.handleTools)
	mux.HandleFunc("/v1/runs", h.handleRuns)
	mux.HandleFunc("/v1/runs/", h.handleRunEvents)
	mux.HandleFunc("/v1/audit-logs", h.handleAuditLogs)
	return mux
}

func (h *Handler) handleHealth(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, map[string]string{"status": "ok", "service": "lbadp-control-plane-api"})
}

func (h *Handler) handleApps(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		methodNotAllowed(w)
		return
	}

	var input service.CreateAppInput
	if err := json.NewDecoder(r.Body).Decode(&input); err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}

	app, err := h.service.CreateApp(r.Context(), input)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusCreated, app)
}

func (h *Handler) handleAppSubtree(w http.ResponseWriter, r *http.Request) {
	path := strings.TrimPrefix(r.URL.Path, "/v1/apps/")
	switch {
	case r.Method == http.MethodGet && !strings.Contains(path, "/"):
		app, err := h.service.GetApp(r.Context(), path)
		if err != nil {
			status := http.StatusInternalServerError
			if service.IsNotFound(err) {
				status = http.StatusNotFound
			}
			writeError(w, status, err)
			return
		}
		writeJSON(w, http.StatusOK, app)
	case strings.HasSuffix(path, "/tool-bindings") && r.Method == http.MethodPost:
		var input service.CreateBindingInput
		if err := json.NewDecoder(r.Body).Decode(&input); err != nil {
			writeError(w, http.StatusBadRequest, err)
			return
		}
		input.AppID = strings.TrimSuffix(path, "/tool-bindings")
		binding, err := h.service.CreateBinding(r.Context(), input)
		if err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
		writeJSON(w, http.StatusCreated, binding)
	case strings.HasSuffix(path, "/webhook-endpoints") && r.Method == http.MethodPost:
		var input service.CreateWebhookInput
		if err := json.NewDecoder(r.Body).Decode(&input); err != nil {
			writeError(w, http.StatusBadRequest, err)
			return
		}
		input.AppID = strings.TrimSuffix(path, "/webhook-endpoints")
		webhook, err := h.service.CreateWebhook(r.Context(), input)
		if err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
		writeJSON(w, http.StatusCreated, webhook)
	case strings.HasSuffix(path, "/config") && r.Method == http.MethodGet:
		appID := strings.TrimSuffix(path, "/config")
		app, err := h.service.GetApp(r.Context(), appID)
		if err != nil {
			writeError(w, http.StatusNotFound, err)
			return
		}
		writeJSON(w, http.StatusOK, map[string]any{
			"app":              app,
			"runtime_endpoint": "http://localhost:8081",
			"tool_executor":    "http://localhost:8083",
			"event_dispatcher": "http://localhost:8084",
		})
	default:
		methodNotAllowed(w)
	}
}

func (h *Handler) handleAssistants(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		methodNotAllowed(w)
		return
	}

	var input service.CreateAssistantInput
	if err := json.NewDecoder(r.Body).Decode(&input); err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}

	assistant, err := h.service.CreateAssistant(r.Context(), input)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusCreated, assistant)
}

func (h *Handler) handleAssistantSubtree(w http.ResponseWriter, r *http.Request) {
	path := strings.TrimPrefix(r.URL.Path, "/v1/assistants/")
	switch {
	case strings.HasSuffix(path, "/versions") && r.Method == http.MethodPost:
		var input service.CreateVersionInput
		if err := json.NewDecoder(r.Body).Decode(&input); err != nil {
			writeError(w, http.StatusBadRequest, err)
			return
		}
		input.AssistantID = strings.TrimSuffix(path, "/versions")
		version, err := h.service.CreateVersion(r.Context(), input)
		if err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
		writeJSON(w, http.StatusCreated, version)
	case strings.HasSuffix(path, "/releases") && r.Method == http.MethodPost:
		var input service.CreateReleaseInput
		if err := json.NewDecoder(r.Body).Decode(&input); err != nil {
			writeError(w, http.StatusBadRequest, err)
			return
		}
		input.AssistantID = strings.TrimSuffix(path, "/releases")
		release, err := h.service.CreateRelease(r.Context(), input)
		if err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
		writeJSON(w, http.StatusCreated, release)
	default:
		methodNotAllowed(w)
	}
}

func (h *Handler) handleTools(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		methodNotAllowed(w)
		return
	}

	var input service.CreateToolInput
	if err := json.NewDecoder(r.Body).Decode(&input); err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}

	tool, err := h.service.CreateTool(r.Context(), input)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusCreated, tool)
}

func (h *Handler) handleRuns(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet {
		methodNotAllowed(w)
		return
	}

	items, err := h.service.ListRuns(r.Context())
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"items": items})
}

func (h *Handler) handleRunEvents(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet || !strings.HasSuffix(r.URL.Path, "/events") {
		methodNotAllowed(w)
		return
	}
	runID := strings.TrimSuffix(strings.TrimPrefix(r.URL.Path, "/v1/runs/"), "/events")
	writeJSON(w, http.StatusOK, map[string]any{
		"run_id": runID,
		"events": []map[string]string{
			{"event_type": "run.started", "status": "running"},
			{"event_type": "message.completed", "status": "text"},
			{"event_type": "run.completed", "status": "completed"},
		},
	})
}

func (h *Handler) handleAuditLogs(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet {
		methodNotAllowed(w)
		return
	}

	items, err := h.service.ListAuditLogs(r.Context())
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"items": items})
}

func writeJSON(w http.ResponseWriter, status int, payload any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(payload)
}

func writeError(w http.ResponseWriter, status int, err error) {
	if err == nil {
		err = errors.New("unknown error")
	}
	writeJSON(w, status, map[string]string{"error": err.Error()})
}

func methodNotAllowed(w http.ResponseWriter) {
	writeError(w, http.StatusMethodNotAllowed, errors.New("method not allowed"))
}
