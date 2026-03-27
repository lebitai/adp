# LEBITAI 平台级方案 v2

## Summary

LEBITAI 应定义为自有品牌的 **智能体开发平台 + 运行时 + 前台交付层**，不是某个客服产品的后端。平台要对标腾讯云 ADP 的 `LLM+RAG + Workflow + Multi-agent + Widget`，同时吸收 OpenAI/Meta/MCP/OTel 的主流方向，但**核心实现自建**，核心服务只用 `Rust / Go`。  
默认决策：`混合模型托管`、`双模开发范式`、`共享控制面 + 可选专属数据面`、`skills / MCP / widgets / observability` 全部一等公民。  
推断：既然目标是长期掌握核心链路，平台核心不应依赖 LiteLLM、LangGraph、Langfuse 之类框架作为“内核”，而应参考其设计思想，自己实现运行时、模型网关、追踪语义和交付协议。

## 平台必须具备的核心能力

- **平台控制面**
  - 多租户资源模型：`tenant / workspace / app / assistant / workflow / skill / tool / mcp_server / knowledge_source / widget / eval_suite / policy`
  - 版本与发布：草稿、版本、灰度、回滚、环境隔离、审批发布
  - 统一配置：模型路由、检索策略、记忆策略、工具白名单、预算、策略、SLO
  - 平台运营：使用量、成本、命中率、升级率、失败归因、回放、AB 实验、离线评测

- **运行时数据面**
  - Stateful runtime：`session / run / step / event / checkpoint / resume / replay`
  - Workflow engine：顺序、并行、条件分支、等待输入、审批节点、长任务异步恢复
  - Multi-agent：triage、planner、specialist、reviewer、handoff agent
  - Skills：平台内可版本化、可组合、可授权、可测试的能力包
  - MCP：内置 MCP client + MCP server，支持 `stdio` 和 `Streamable HTTP`
  - Tool runtime：schema 校验、超时、重试、熔断、缓存、权限、审计
  - Retrieval：hybrid search、rerank、metadata filter、多知识源路由、引用回传
  - Multimodal：文本、文件、图片、音频、Widget 表单输入
  - Handoff：审批、人工接管、外部工单/客服台同步

- **企业安全与治理**
  - OIDC/SAML/SCIM、API key、service token、租户级 KMS/Vault
  - 细粒度授权：租户、应用、助手、技能、工具、知识源、MCP server
  - 数据治理：PII 标签、脱敏、加密、保留策略、审计导出
  - 沙箱：高风险 skill / tool / code-execution 运行在隔离容器或 microVM
  - 专属数据面能力：向量库、对象存储、运行时 worker、密钥可按租户隔离

- **前台交付层**
  - 文本不是唯一输出，平台必须输出 `widget schema + ui payload + action contracts`
  - 支持表单、按钮、确认卡片、进度卡片、引用卡片、审批卡片、结果面板
  - 前台产品可嵌入统一 Assistant SDK，而不是每个产品重复造一套会话 UI

## 推荐技术框架与实现分工

- **Go 控制面**
  - `Go + Gin/Chi + Connect-go/gRPC`
  - 负责租户/应用/助手/发布/权限/API 网关/企业集成/Admin Console BFF
  - 原因：企业 API、控制面 CRUD、服务集成、可维护性成熟，且与现有产品生态兼容

- **Rust 运行时核心**
  - `Rust + Tokio + Axum + Tonic + Tower + Serde + SQLx`
  - 负责 session runtime、workflow executor、event bus consumer、tool sandbox gateway、realtime stream、MCP transport、artifact pipeline
  - 原因：高并发、内存安全、长连接、低延迟、适合平台 data plane

- **统一模型网关**
  - 自建 `Model Gateway`，不用外部框架做内核
  - provider adapters：`OpenAI / xAI / Anthropic / Azure OpenAI / 火山 / 阿里 / 腾讯混元 / vLLM / SGLang / TGI`
  - 能力：路由、fallback、rate limit、budget、provider health、prompt caching、结构化输出、tool-call normalization

- **存储与检索抽象**
  - 元数据主库：`PostgreSQL`
  - 向量与检索：默认 `Postgres + pgvector + tsvector`，同时提供 `Qdrant / Weaviate / Milvus / OpenSearch` provider 接口
  - Blob/Object：定义统一 `BlobStore` 接口，driver 支持 `S3-compatible / COS / MinIO / GCS / Azure Blob / local`
  - 事件流：`NATS JetStream` 作为平台默认事件总线
  - 缓存与短期记忆：`Redis`
  - 原因：都属于成熟、可替换、企业可控的基础设施，不锁定单一云厂商

- **Skills / MCP / Sandbox**
  - `Skill` 定义为平台原生 artifact：`prompt + toolset + widget pack + memory policy + eval suite + release config`
  - MCP 作为协议层一等公民：MCP server 注册、发现、鉴权、审计、配额、租户隔离
  - 高风险执行环境：`Firecracker / Kata Containers / gVisor` 三选一，默认 `Firecracker`
  - 原因：skills 和 MCP 不应只是“接一下”，而要进入平台资源模型与权限模型

- **可观测与评测**
  - `OpenTelemetry` 作为统一语义层，trace/log/metric/event 全部打通
  - 指标与告警：Prometheus / VictoriaMetrics
  - trace 存储：Tempo 或 Jaeger
  - 日志：Loki / ClickHouse 二选一，默认 `Loki`
  - 评测：平台内建 Eval Runner，支持回放集、基准集、线上 shadow eval
  - 原因：要掌握核心链路，观测语义必须自己定义，不能只依赖第三方 AI tracing 产品

## 平台公共接口与类型

- **控制面 API**
  - `tenants, apps, assistants, workflows, skills, tools, mcp_servers, knowledge_sources, widgets, eval_suites, releases`
- **运行时 API**
  - `sessions, runs, events, approvals, artifacts, traces`
- **工具协议**
  - 统一 `ToolSpec`：`name / description / input_schema / output_schema / annotations / auth_scope / timeout / cache_policy`
- **Skill 协议**
  - 统一 `SkillSpec`：`entry_strategy / allowed_tools / allowed_mcp / memory_policy / widget_pack / eval_suite / release_policy`
- **前台交付协议**
  - `AssistantMessage = text | rich_content | widget | progress | approval_request | handoff_notice`
  - `WidgetSpec = manifest + JSON Schema + action bindings + ui payload`

## 前台产品侧必须具备的功能

- 统一 Assistant SDK：Web、Miniapp、移动端嵌入同一交互协议
- 会话管理：新建、恢复、历史、归档、跨端同步
- Context 注入：页面上下文、用户身份、业务对象、选中内容、附件
- Widget 渲染：表单、卡片、按钮、确认、进度、审批
- 多模态输入：文本、截图、文件、语音
- 结果交付：引用来源、结构化结果、任务进度、失败原因、traceId
- 人工接管：转人工、审批、补充材料、状态回流
- 反馈闭环：满意度、纠错、未解决、推荐问题
- 安全展示：权限提示、敏感操作确认、数据来源说明

## 验收与测试场景

- 新租户可以独立接入自己的对象存储、向量库、模型 provider、MCP servers
- 同一 skill 可在两个不同 app 中复用，但权限与知识源隔离正确
- 同一 assistant 可在文本、Widget、审批三种交付模式下完成同一任务闭环
- 外部模型与自托管模型可统一路由并保留一致的 tool-call / trace 语义
- 高风险 tool 调用必须经过策略引擎或审批节点
- 平台可以完整回放一次 run：用户输入、模型决策、检索、工具、widget、审批、最终输出
- 前台产品能不感知底层 provider 差异，只消费统一 `session/run/event/widget` 协议

## Assumptions

- LEBITAI 是长期平台，不以某个单一业务场景做数据模型中心
- 核心运行时、模型网关、追踪语义、skill 资源模型、widget 协议都自建
- 第三方开源框架只作为参考或局部集成，不做平台核心依赖
- 存储和推理都必须 provider-agnostic，不绑定 COS、不绑定单一模型 API、不绑定单一向量库
- 现有 Minipoetry 只作为首个接入产品，不反向定义平台边界

## References

- 腾讯云 ADP 产品页：`LLM+RAG / Workflow / Multi-agent / 异步工作流` 与企业场景定位  
  [https://cloud.tencent.com/product/adp](https://cloud.tencent.com/product/adp)
- 腾讯云 ADP Widget：`JSON Schema -> 富交互组件 -> 用户交互回传 -> 任务闭环`，且兼容 OpenAI Widget 接口规范  
  [https://cloud.tencent.com/developer/article/2620076](https://cloud.tencent.com/developer/article/2620076)
- OpenAI 官方实践：stateful conversations、tools、tracing、agent orchestration 是平台级能力，不应只是聊天 API  
  [https://developers.openai.com/cookbook/examples/agents_sdk/app_assistant_voice_agents/](https://developers.openai.com/cookbook/examples/agents_sdk/app_assistant_voice_agents/)
- MCP 官方：`Streamable HTTP`、OAuth 2.1、tool annotations、resumability、elicitation 已是主流协议方向  
  [https://modelcontextprotocol.io/specification/2025-11-25/basic/transports](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)  
  [https://modelcontextprotocol.io/specification/2025-03-26/changelog](https://modelcontextprotocol.io/specification/2025-03-26/changelog)
- OpenTelemetry 官方：trace / metrics / logs 统一观测语义是事实标准  
  [https://opentelemetry.io/docs/](https://opentelemetry.io/docs/)
