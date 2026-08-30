# CODEBUDDY.md This file provides guidance to CodeBuddy when working with code in this repository.

## 项目概览

`discord-bridge` 是一个纯只读的 Discord 命令行工具（Rust 单二进制 `dsc`）：使用用户账号 token（非 Bot token）查看当前账号、已加入的服务器（guild）、服务器下的频道、频道里的消息。同一套数据能力同时暴露给 CLI（clap）和 MCP server（stdio，JSON-RPC 2.0）两种入口。所有代码注释与用户可见文案均为简体中文。

## 常用命令

- 构建（调试）：`cargo build`；产物在 `target/debug/dsc`。
- 构建（发布，strip 后体积更小）：`cargo build --release`；产物在 `target/release/dsc`。修改 `Cargo.toml` 中 `[[bin]] name` 可改命令名。
- 运行：所有子命令都需要 `DISCORD_TOKEN` 环境变量，例如 `DISCORD_TOKEN='xxx' cargo run -- me` / `cargo run -- guilds`。token 缺失时打印完整配置指引并以退出码 2 退出。
- 静态检查：`cargo clippy -- -D warnings`。
- 格式化：`cargo fmt`。
- 测试：`cargo test`。当前代码库还没有任何测试（无 `#[cfg(test)]` 模块、无 `tests/` 目录），该命令仅编译通过；新增测试后用 `cargo test <名称子串>` 跑单个测试。

## 架构说明

### 整体分层

这是一个扁平的模块化二进制 crate（`edition 2021`，依赖：clap / reqwest(rustls) / serde / tokio / thiserror / chrono）。七个文件构成清晰的分层：

```
main.rs    CLI 入口：clap 解析、错误到退出码的映射
mcp.rs     MCP 入口：stdio 上的 JSON-RPC 循环，把工具调用分发到 service
service.rs 核心业务：所有取数/翻页/参数校验逻辑（CLI 与 MCP 共用）
client.rs  网络层：DiscordClient，HTTP GET + 429/5xx 自动重试
models.rs  数据层：Discord API 响应的 serde 结构体
output.rs  展示层：models → 人类可读文本 / JSON 字符串（纯函数）
error.rs   错误模型：AppError + API 错误解析 + 人类可读提示
```

调用方向为单向依赖：入口（main/mcp）→ `service` → `client`/`models` → `output` → `error`。模块间通过 `crate::` 引用，没有循环依赖。core 的取数逻辑（`service`）与展示逻辑（`output`）完全解耦：service 返回 `Vec<Model>`，output 是 `(model, json: bool) -> String` 的纯函数。

### 双入口共享 service

CLI 和 MCP 是同一套业务的两个壳，这是本项目最需要理解的设计点。新增一个能力（例如"查看服务器成员"）需要同时改四处：

1. `main.rs`：`Command` 枚举加变体 + `run()` 里的分发分支（含 clap 参数与别名）。
2. `service.rs`：新增取数函数（或复用现有函数）。
3. `output.rs`：新增渲染函数（人类可读 + JSON 两个分支）。
4. `mcp.rs`：`tools()` 里加工具 schema 定义（含 `inputSchema`），`dispatch()` 里加参数解析与调用分支，参数解析用 `req_str`/`opt_str`/`opt_u32`/`opt_bool` 这组辅助函数。

CLI 侧 `--json` 是全局 flag；MCP 侧每个工具用 `format` 参数（`"text"`/`"json"`）表达同样的语义，最终都交给同一批 `output::*` 函数。改业务逻辑时不要只改 CLI 或只改 MCP，两处必须同步。

### 网络与重试（client.rs）

`DiscordClient` 从环境变量 `DISCORD_TOKEN` 构造（`from_env()`，token 为空或缺失返回 `AppError::MissingToken`；以 `"Bot "` 开头会打印提示）。所有请求固定头：`AUTHORIZATION` = token、浏览器 UA、`ACCEPT_LANGUAGE: zh-CN`。`send()` 内建重试：429 与 5xx 时按 `retry_after`（响应体或 header 中的 JSON 字段）等待后重试，最多 4 次，等待时间 clamp 到 0.5–60 秒；其它非 2xx 状态直接走 `parse_api_error` 转成带人类可读提示的 `AppError::Api`。CLI 侧所有 `eprintln!("[提示] ...")` 是非致命提示（重试、参数 clamp、截断等），不影响退出码。

### 翻页与游标（service.rs）

- guilds 翻页：`/users/@me/guilds?limit=200&after=<id>`，用最后一条的 id 作为 `after` 游标，批长不足页大小或游标不前进即停。
- messages 翻页（`paginate()`）：方向由 `after` 参数决定——传了 `after` 往后翻（取更新），否则默认往前翻（取更旧，`before` 游标）。Discord 返回最新在前，所以"往前"用 `batch.last()` 的 id 更新游标，"往后"用 `batch.first()` 的 id。游标不前进时停止，防止死循环。`--all` 受 `max`（默认 1000）上限约束，超了会截断并打印提示。
- 参数校验：`around` 与 `all` 互斥；limit/max 有下限；`clamp()` 把单次条数限制在 API 上限内（guilds 200 / messages 100）。
- 消息排序：snowflake id 解析成 `u64` 后排序（`sort()`），`asc` 决定正序/倒序，输出与 Discord API 返回顺序无关。

### 数据模型（models.rs）

结构体严格按 Discord API 字段命名，几乎所有可选字段都带 `#[serde(default)]`，因为用户账号视角的返回差异很大（频道类型 `type` 字段用 `rename` 映射到 `kind`）。`Channel::type_name()` 把数字类型翻译成中文；`User::display_name()` 处理 global_name/username/discriminator 的降级逻辑。新增字段时保持"尽量 default、容忍缺失"的惯例，避免反序列化失败。

### 错误处理约定（error.rs）

`AppError` 用 thiserror 定义：`MissingToken`（退出码 2）、`Request`/`Io`/`Json`/`Decode`（网络与解析）、`Api`（带 status/code/message/hint，hint 来自 `hint_for()` 按状态码给的中文排查建议）、`Usage`（参数冲突）。`main()` 对 `MissingToken` 退出 2，其余错误打印错误链（`source()`）后退 1。MCP 侧不退出进程，错误经 `call_tool` 包装成 `isError: true` 的文本结果返回给客户端。MCP 模式下 token 是"每次调用工具时才读取"，这样没配 token 也能正常启动 server。

### MCP server（mcp.rs）

手写实现（无 mcp-sdk 依赖）：按行读 stdin 的 JSON-RPC，`handle()` 支持 `initialize` / `ping` / `tools/list` / `tools/call` / `resources/list` / `prompts/list`（后两个返回空列表）。协议版本协商：支持 `2025-06-18` / `2025-03-26` / `2024-11-05`，不支持的版本回退到 `2025-06-18` 并打印提示。通知（无 `id`）不回包。

### 输出格式（output.rs）

人类可读输出用 `pad()` 对齐列——按 CJK 宽字符（`is_wide()` 判断，占 2 列）计算显示宽度，中英文混排时列才对齐；时间戳统一转本地时区 `%Y-%m-%d %H:%M:%S`。`channels` 渲染按 `kind == 4`（分类）归组、`parent_id` 挂子频道、无父级的进"未归类"区，按 `position` 排序。`messages` 渲染末尾会提示继续翻页的 `--before <最旧id>` 命令。

### 其它约定

- 环境变量：只读 `DISCORD_TOKEN`，无配置文件；`.gitignore` 忽略 `.env` 与 `*.token`。
- 退出码：0 成功，1 运行错误，2 缺 token。
- 单测目前为零，但工具的核心逻辑（`clamp`、`sort`、`pad`、`hint_for`、`paginate` 游标推进）都是纯函数，非常适合补测试。
