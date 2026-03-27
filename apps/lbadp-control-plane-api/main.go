package main

import (
	"context"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/lebitai/agent/internal/controlplane/httpapi"
	"github.com/lebitai/agent/internal/controlplane/service"
	"github.com/lebitai/agent/internal/controlplane/store"
)

func main() {
	logger := slog.New(slog.NewJSONHandler(os.Stdout, nil))
	slog.SetDefault(logger)

	addr := os.Getenv("LISTEN_ADDR")
	if addr == "" {
		addr = ":8080"
	}

	databaseURL := os.Getenv("CONTROL_PLANE_DATABASE_URL")
	var storage interface {
		service.Store
		Close() error
	}
	if databaseURL == "" {
		logger.Warn("control plane database not configured, falling back to memory store")
		storage = store.NewMemoryStore()
	} else {
		postgresStore, err := store.NewPostgresStore(context.Background(), databaseURL)
		if err != nil {
			logger.Error("failed to initialize postgres store", "err", err)
			os.Exit(1)
		}
		storage = postgresStore
		defer storage.Close()
	}

	svc := service.New(storage)
	handler := httpapi.New(svc, logger)
	server := &http.Server{
		Addr:    addr,
		Handler: handler.Routes(),
	}

	go func() {
		logger.Info("control plane api starting", "addr", addr)
		if err := server.ListenAndServe(); err != nil && err != http.ErrServerClosed {
			logger.Error("control plane api stopped unexpectedly", "err", err)
			os.Exit(1)
		}
	}()

	shutdownOnSignal(server, logger)
}

func shutdownOnSignal(server *http.Server, logger *slog.Logger) {
	signals := make(chan os.Signal, 1)
	signal.Notify(signals, syscall.SIGINT, syscall.SIGTERM)
	<-signals

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := server.Shutdown(ctx); err != nil {
		logger.Error("control plane shutdown failed", "err", err)
		return
	}
	logger.Info("control plane api stopped")
}
