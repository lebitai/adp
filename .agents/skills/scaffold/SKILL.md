---
name: scaffold
description: 生成 Go 服务或 Rust 模块的脚手架代码，遵循 lebitai/agent 规划目录结构。当用户提到"scaffold"、"脚手架"、"新建服务"、"新建模块"、"new service"、"new crate"时使用。
disable-model-invocation: true
---

# 脚手架生成技能

## 参数格式

```
/scaffold <类型> <名称>
```

**类型**：`go-service` | `go-pkg` | `rust-crate` | `proto`

**名称**：小写，连字符分隔（如 `model-gateway`、`rt-session`）

示例：
- `/scaffold go-service apiserver`
- `/scaffold go-pkg tenant`
- `/scaffold rust-crate rt-workflow`
- `/scaffold proto agent`

如果未提供参数，提示用户按上述格式重新输入。

---

## 类型：go-service

在 `cmd/<名称>/` 下创建：

**`cmd/<名称>/main.go`**：
```go
package main

import (
	"context"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"
)

func main() {
	logger := slog.New(slog.NewJSONHandler(os.Stdout, nil))
	slog.SetDefault(logger)

	addr := os.Getenv("LISTEN_ADDR")
	if addr == "" {
		addr = ":8080"
	}

	srv := &http.Server{Addr: addr}

	go func() {
		slog.Info("server starting", "addr", addr)
		if err := srv.ListenAndServe(); err != nil && err != http.ErrServerClosed {
			slog.Error("server error", "err", err)
			os.Exit(1)
		}
	}()

	quit := make(chan os.Signal, 1)
	signal.Notify(quit, syscall.SIGINT, syscall.SIGTERM)
	<-quit

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := srv.Shutdown(ctx); err != nil {
		slog.Error("shutdown error", "err", err)
	}
	slog.Info("server stopped")
}
```

**`cmd/<名称>/README.md`**：一行说明该服务的职责。

生成后：若根目录没有 `go.mod`，提醒用户运行 `go mod init github.com/lebitai/agent`。

---

## 类型：go-pkg

在 `internal/<名称>/` 下创建：

**`internal/<名称>/<名称>.go`**（包名与目录名一致）：
```go
package <名称>

import "context"

// Service defines the core interface for the <名称> domain.
type Service interface {
	// TODO: define methods
}

// Repository defines the data access interface for the <名称> domain.
type Repository interface {
	// TODO: define methods
}
```

**`internal/<名称>/<名称>_test.go`**：
```go
package <名称>_test

import "testing"

func TestPlaceholder(t *testing.T) {
	t.Skip("not implemented")
}
```

---

## 类型：rust-crate

在 `runtime/crates/<名称>/` 下创建：

**`runtime/crates/<名称>/Cargo.toml`**：
```toml
[package]
name = "<名称>"
version = "0.1.0"
edition = "2021"

[dependencies]
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
thiserror = "1"
tracing = "0.1"
```
额外依赖规则（根据名称判断）：
- 含 `mcp` 或 `stream`：添加 `axum = "0.8"` 和 `tonic = "0.12"`
- 含 `session` 或 `workflow`：添加 `sqlx = { version = "0.8", features = ["postgres", "runtime-tokio"] }`

**`runtime/crates/<名称>/src/lib.rs`**：
```rust
#![warn(clippy::all)]

pub mod error;

pub use error::Error;

pub type Result<T> = std::result::Result<T, Error>;

// TODO: define the core trait for this crate
```

**`runtime/crates/<名称>/src/error.rs`**：
```rust
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("internal error: {0}")]
    Internal(String),
}
```

**更新 `runtime/Cargo.toml` workspace members**：
- 若 `runtime/Cargo.toml` 存在：在 `[workspace] members` 列表中添加 `"crates/<名称>"`
- 若不存在：创建 `runtime/Cargo.toml`：
  ```toml
  [workspace]
  resolver = "2"
  members = [
      "crates/<名称>",
  ]
  ```

---

## 类型：proto

在 `proto/<名称>/v1/` 下创建：

**`proto/<名称>/v1/<名称>.proto`**：
```proto
syntax = "proto3";

package lebitai.<名称>.v1;

option go_package = "github.com/lebitai/agent/proto/<名称>/v1;<名称>v1";

// <名称_pascal_case>Service defines the RPC interface for the <名称> domain.
service <名称_pascal_case>Service {
    // TODO: define RPC methods
}

// TODO: define request/response message types
```
（`<名称_pascal_case>` 为名称的 PascalCase 形式，如 `agent` → `Agent`）

---

## 生成后统一输出

列出所有已创建的文件，并给出下一步建议（如需要运行的初始化命令）。
