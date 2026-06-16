# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

本文件为 Claude Code（claude.ai/code）提供 lebitai/agent 仓库的协作规范。

LEBITAI Agent 是自有品牌的智能体开发平台 + 运行时 + 前台交付层，核心链路自建。详细架构设计见 `docs/architecture/00-overview.md`

---

## 0. 系统架构速览

**LebitADP** 是一套以 AI Agent 为核心的开发平台，由三层组成：

| 层次 | 服务 | 语言 | 端口 | 职责 |
|------|------|------|------|------|
| 控制面 | `lbadp-control-plane-api` | Go | `:8080` | App/助手/工具/Webhook 管理 |
| 控制台 | `lbadp-console-web` | TypeScript/React | Vite | 运营管理 UI |
| 运行时 | `lbadp-runtime-api` | Rust/Axum | `:8081` | Session/Run/消息入口 |
| 运行时 | `lbadp-model-gateway` | Rust/Axum | `:8082` | LLM Provider 归一化 |
| 运行时 | `lbadp-tool-executor` | Rust/Axum | `:8083` | 工具调用网关 |
| 运行时 | `lbadp-event-dispatcher` | Rust/Axum | `:8084` | Webhook 签名投递 |

**核心请求链路**: 产品端 → runtime-api → model-gateway → tool-executor / event-dispatcher
**基础设施**: PostgreSQL 16 (`:5432`) · NATS 2.10 JetStream (`:4222`) · Redis 7 · MinIO
**合约定义**: `proto/` (Protobuf + OpenAPI) · 共享 Rust 类型: `runtime/crates/adp-contracts/`

---

## 0.1 常用命令

### Go（控制面）
```bash
go test ./...                          # 所有 Go 测试
go test ./internal/controlplane/...   # 单包测试
golangci-lint run                      # lint（提交前必须通过）
go run ./apps/lbadp-control-plane-api # 启动控制面
```

### Rust（运行时）
```bash
cargo test --manifest-path runtime/Cargo.toml              # 所有 Rust 测试
cargo test --manifest-path runtime/Cargo.toml -p <crate>   # 单 crate 测试
cargo clippy --manifest-path runtime/Cargo.toml -- -D warnings  # lint（提交前必须通过）
cargo fmt --manifest-path runtime/Cargo.toml               # 格式化
```

### 前端（Console）
```bash
pnpm --filter lbadp-console-web dev    # 开发服务器
pnpm --filter lbadp-console-web build  # 生产构建（含 TypeScript 类型检查）
```

### 本地联调
```bash
docker compose -f deploy/docker-compose.yml up -d  # 启动基础设施（PG/NATS/Redis/MinIO）
bash scripts/local-e2e.sh                          # 完整端到端测试（启动全部服务并验证链路）
```

---

## 1. 核心约定

- **语言约定**: 搜索英文，回复中文，代码注释英文
- **Git 提交**: commit message **必须英文**
- **禁止硬编码**: 产品文案统一由 i18n JSON 维护
- **最小化修改**: 控制变更面，避免影响无关模块
- **Plan 模式**: 方案需 xiaoliwe 评审后才能执行代码修改
- **Context7 MCP**: 遇到库/API 文档、代码生成、配置步骤时，主动使用 Context7 MCP 获取最新文档，无需用户显式要求

---

## 2. Core Principles

- **Simplicity First**: Make every change as simple as possible. Impact minimal code.
- **No Laziness**: Find root causes. No temporary fixes. Senior developer standards.
- **Minimal Impact**: Changes should only touch what's necessary. Avoid introducing bugs.

---

## 3. 开发规范

### 3.1 通用准则

- 遵循 **Clean Code** 原则（结构、命名、依赖、测试）
- 关注**圈复杂度**：能拆则拆、能复用则复用
- **模块化设计**：合适场景用设计模式，但不为模式而模式
- **i18n**: 默认中文，禁止页面代码硬编码文案
- **环境变量**: `.env` 不提交，同步维护 `.env.example`

### 3.2 根目录文件限制

> **禁止在根目录创建未经许可的文件**

| 类型     | 允许文件                                         |
| -------- | ------------------------------------------------ |
| 入口文档 | `README.md`, `CLAUDE.md`, `LICENSE`              |
| 配置文件 | `.env*`, `*.json`, `*.yml`, `*.ts`, `Makefile`   |
| 忽略规则 | `.gitignore`, `.prettierignore`, `.editorconfig` |

**禁止**: 进度日志→`docs/progress/`，临时文件→`.gitignore`，新文档→`docs/`

### 3.3 文档生成规则

- 默认**不创建**任何新文档
- 仅在明确要求时才生成 README/设计文档
- No backward compatibility, break old formats freely

### 3.4 Go 编码规范

**提交前必须**: `golangci-lint run`

| 指标     | 限制 | 说明             |
| -------- | ---- | ---------------- |
| 圈复杂度 | ≤ 15 | 超过需拆分       |
| 函数行数 | ≤ 80 | 单函数最大行数   |
| 函数参数 | ≤ 5  | 超过用结构体封装 |
| 嵌套深度 | ≤ 4  | if/for 嵌套层数  |

### 3.5 Rust 编码规范

- `rustfmt` 格式化
- `cargo clippy -- -D warnings`（警告视为错误）

### 3.6 前端编码规范

- UI 文本提取到 `locales/`
- 样式分离到独立 CSS/LESS 文件
- 响应式布局，适配不同屏幕

---

## 4. Git 规范

### 4.1 基本规则

- **主分支**: `main`（唯一稳定分支，禁止直接开发）
- **提交格式**: `feat/fix/docs/refactor/test/chore`
- **提交语言**: **必须英文**
- **协作者**: 仅 xiaoliwe（禁止 AI 账号）

### 4.2 分支工作流

> ⚠️ **AI 提醒规则**: 如发现在 `main` 分支上进行功能开发、修复、重构或文档编写，**必须提醒用户新开分支**。

```bash
git checkout main && git pull
git checkout -b <type>/<module>-<description>
git add . && git commit -m "<type>(<scope>): <message>"
git push origin <branch-name>
# PR 审核通过后合并，72小时内分支不删除
```

**分支命名**:

| 类型   | 格式                          | 示例                           |
| ------ | ----------------------------- | ------------------------------ |
| 新功能 | `feat/<module>-<description>` | `feat/league-ranking-tabs`     |
| 修复   | `fix/<module>-<description>`  | `fix/knowledge-book-learning`  |
| 重构   | `refactor/<description>`      | `refactor/api-response-format` |
| 文档   | `docs/<description>`          | `docs/deployment-guide`        |

### 4.3 提交验证规则（必须遵守）

> ⚠️ **源自 PR #287 空合并事故**：commit-msg hook 静默失败导致 commit 未生效，空分支被推送并合并。

| 步骤 | 操作后            | 验证命令                                               | 失败处理                                             |
| ---- | ----------------- | ------------------------------------------------------ | ---------------------------------------------------- |
| 1    | `git commit`      | `git log -1 --oneline` 确认 commit 存在                | exit code ≠ 0 则重试，husky 损坏时加 `--no-verify`  |
| 2    | `git push` 前     | `git log --oneline HEAD --not origin/main` 确认不为空  | 列表为空则停止，排查 commit 丢失原因                 |
| 3    | `gh pr create` 前 | `git diff --stat origin/main..HEAD` 确认文件变更正确   | 变更列表为空则禁止创建 PR                            |

**Worktree 特殊说明**: `.husky/_/husky.sh` 在 worktree 中可能不存在，遇到 hook 失败时使用 `git commit --no-verify`。
