package httpapi_test

import (
	"bytes"
	"encoding/json"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/lebitai/agent/internal/controlplane/httpapi"
	"github.com/lebitai/agent/internal/controlplane/service"
	"github.com/lebitai/agent/internal/controlplane/store"
)

func TestCreateAndGetApp(t *testing.T) {
	svc := service.New(store.NewMemoryStore())
	handler := httpapi.New(svc, slog.Default()).Routes()

	body, _ := json.Marshal(map[string]string{
		"tenant_id":    "tenant_a",
		"workspace_id": "ws_a",
		"name":         "App A",
		"slug":         "app-a",
	})

	createReq := httptest.NewRequest(http.MethodPost, "/v1/apps", bytes.NewReader(body))
	createRes := httptest.NewRecorder()
	handler.ServeHTTP(createRes, createReq)
	if createRes.Code != http.StatusCreated {
		t.Fatalf("expected create status %d, got %d", http.StatusCreated, createRes.Code)
	}

	var app struct {
		ID string `json:"id"`
	}
	if err := json.Unmarshal(createRes.Body.Bytes(), &app); err != nil {
		t.Fatalf("unmarshal create response: %v", err)
	}

	getReq := httptest.NewRequest(http.MethodGet, "/v1/apps/"+app.ID, nil)
	getRes := httptest.NewRecorder()
	handler.ServeHTTP(getRes, getReq)
	if getRes.Code != http.StatusOK {
		t.Fatalf("expected get status %d, got %d", http.StatusOK, getRes.Code)
	}
}
