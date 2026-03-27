package main

import (
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"io"
	"log/slog"
	"net/http"
	"os"
	"sync"
	"time"
)

type replayStore struct {
	mu   sync.Mutex
	seen map[string]time.Time
	ttl  time.Duration
}

type webhookEnvelope struct {
	EventID           string          `json:"event_id"`
	EventType         string          `json:"event_type"`
	ExternalSessionID string          `json:"external_session_id"`
	ExternalRunID     string          `json:"external_run_id"`
	Payload           json.RawMessage `json:"payload"`
}

func main() {
	logger := slog.New(slog.NewJSONHandler(os.Stdout, nil))
	secret := os.Getenv("LBADP_WEBHOOK_SIGNING_SECRET")
	if secret == "" {
		logger.Error("LBADP_WEBHOOK_SIGNING_SECRET is required")
		os.Exit(1)
	}

	store := &replayStore{
		seen: make(map[string]time.Time),
		ttl:  15 * time.Minute,
	}

	mux := http.NewServeMux()
	mux.HandleFunc("/healthz", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]string{"status": "ok"})
	})
	mux.HandleFunc("/webhooks/lbadp", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost {
			http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
			return
		}

		rawBody, err := io.ReadAll(r.Body)
		if err != nil {
			http.Error(w, "invalid body", http.StatusBadRequest)
			return
		}

		var envelope webhookEnvelope
		if err := json.Unmarshal(rawBody, &envelope); err != nil {
			http.Error(w, "invalid body", http.StatusBadRequest)
			return
		}

		signature := r.Header.Get("X-Agent-Platform-Signature")
		timestamp := r.Header.Get("X-Agent-Platform-Timestamp")
		if signature == "" || timestamp == "" {
			http.Error(w, "missing signature headers", http.StatusUnauthorized)
			return
		}

		if store.seenDelivery(envelope.EventID + ":" + timestamp) {
			http.Error(w, "replayed delivery", http.StatusConflict)
			return
		}

		expected := sign(secret, timestamp, rawBody)
		if !hmac.Equal([]byte(signature), []byte(expected)) {
			http.Error(w, "signature mismatch", http.StatusUnauthorized)
			return
		}

		store.markDelivery(envelope.EventID + ":" + timestamp)

		logger.Info("received lbadp webhook",
			"event_id", envelope.EventID,
			"event_type", envelope.EventType,
			"external_session_id", envelope.ExternalSessionID,
			"external_run_id", envelope.ExternalRunID,
		)

		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]string{"status": "accepted"})
	})

	addr := ":8090"
	logger.Info("webhook receiver example listening", "addr", addr)
	if err := http.ListenAndServe(addr, mux); err != nil {
		logger.Error("webhook receiver failed", "err", err)
		os.Exit(1)
	}
}

func sign(secret, timestamp string, rawBody []byte) string {
	mac := hmac.New(sha256.New, []byte(secret))
	mac.Write([]byte(timestamp))
	mac.Write([]byte("."))
	mac.Write(rawBody)
	return "sha256=" + hex.EncodeToString(mac.Sum(nil))
}

func (s *replayStore) seenDelivery(deliveryID string) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.gcLocked()
	_, exists := s.seen[deliveryID]
	return exists
}

func (s *replayStore) markDelivery(deliveryID string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.gcLocked()
	s.seen[deliveryID] = time.Now().UTC()
}

func (s *replayStore) gcLocked() {
	cutoff := time.Now().UTC().Add(-s.ttl)
	for key, ts := range s.seen {
		if ts.Before(cutoff) {
			delete(s.seen, key)
		}
	}
}
