---
name: arch
description: 按需查阅 LEBITAI Agent 平台架构方案。当用户提到"架构"、"arch"、"技术方案"、"技术选型"、"模块职责"、"设计决策"时使用此技能。
---

读取 `docs/LEBITAI_AGENT_DEV_PLATFORM_PLAN_v2.md`，用中文向用户呈现以下维度的总结：

## 输出维度

### 1. 平台定位
一句话：LEBITAI = 自有品牌智能体开发平台 + 运行时 + 前台交付层。
核心原则：核心链路自建，不依赖 LiteLLM / LangGraph 等外部框架作内核。

### 2. 技术选型
- **Go 控制面**：Go + Gin/Chi + Connect-go/gRPC
- **Rust 运行时**：Rust + Tokio + Axum + Tonic + Tower + Serde + SQLx
- **自建模型网关**：provider adapters 覆盖 OpenAI / xAI / Anthropic / Azure / 火山 / 阿里 / 腾讯混元 / vLLM / SGLang / TGI
- **存储**：PostgreSQL + pgvector + NATS JetStream + Redis + S3-compatible
- **沙箱**：Firecracker（默认）

### 3. 模块职责
- 控制面：租户 / 应用 / 助手 / 发布 / 权限 / API 网关 / 企业集成
- 运行时：session / workflow executor / event bus / tool sandbox / realtime stream / MCP transport
- 模型网关：路由 / fallback / rate limit / budget / tool-call normalization
- 前台交付：widget schema + UI payload + action contracts + Assistant SDK

### 4. 资源模型
核心实体：`tenant / workspace / app / assistant / workflow / skill / tool / mcp_server / knowledge_source / widget / eval_suite / policy`

### 5. 关键设计决策
- Skill 是平台原生 artifact（prompt + toolset + widget pack + memory policy + eval suite）
- MCP 作为协议层一等公民，支持 stdio 和 Streamable HTTP
- 存储全部 provider-agnostic，不绑定单一云厂商
- 前台输出不只是文本，必须支持 widget schema + action contracts

## 追问处理

如果用户有具体问题（某模块详细设计、某技术选型理由），回到原文档定位相关段落，基于实际内容回答。若文档未覆盖该问题，明确告知尚未在方案中定义。

始终用中文回答。
