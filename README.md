# discord-bridge

一个只读的 Discord 命令行工具：用你自己账号的 token，查看加入的服务器、服务器下的频道、频道里的消息。

- 命令名：`dsc`（想改名就改 `Cargo.toml` 里 `[[bin]] name`，重新 build 即可）
- token 只从环境变量 `DISCORD_TOKEN` 读取
- 默认输出人类可读格式，加 `--json` 输出 JSON

## 能力

| 命令 | 作用 |
| --- | --- |
| `dsc me` | 校验 token 是否可用，打印当前账号 |
| `dsc guilds` | 列出账号加入的服务器（`-n` 限制条数，`--all` 自动翻页） |
| `dsc channels <服务器ID>` | 列出该服务器下所有可见频道（按分类归组） |
| `dsc messages <频道ID>` | 拉取消息：默认最新 25 条；`--before` 拉历史；`--all` 翻页拉全 |
| `dsc mcp` | 以 MCP server 运行（默认 stdio，可选 HTTP），让支持 MCP 的客户端/Agent 调用同样四个能力 |

## 安装

```bash
cargo build --release
```

把命令加进 PATH（二选一）：

```bash
# 方式一：复制二进制
cp target/release/dsc /usr/local/bin/

# 方式二：把目录加入 PATH
echo 'export PATH="$PATH:/Users/hanelalo/develop/discord-bridge/target/release"' >> ~/.zshrc
source ~/.zshrc
```

## 配置 token

```bash
export DISCORD_TOKEN='你的token'          # 当前终端生效
echo 'export DISCORD_TOKEN="你的token"' >> ~/.zshrc && source ~/.zshrc   # 永久生效
```

没配置时，任意子命令都会打印完整的配置指引和取 token 的步骤，并以退出码 2 结束。

取 token：浏览器登录 https://discord.com/app → F12 → Network → 随便点开一个频道 → 选一条 `discord.com/api/v10/...` 请求 → Request Headers 里的 `authorization` 值。

## 用法示例

```bash
dsc me
dsc guilds
dsc guilds --all                       # 服务器多到一页装不下
dsc guilds --json | jq -r '.[].id'     # 配合 jq 处理

dsc channels 123456789012345678

dsc messages 987654321098765432                      # 最新 25 条
dsc messages 987654321098765432 -n 100               # 最新 100 条（单次上限 100）
dsc messages 987654321098765432 --before 555555555555555555
                                                     # 这条消息之前的历史
dsc messages 987654321098765432 --all --max 500 --asc # 往前翻页最多 500 条，时间正序
dsc messages 987654321098765432 --after 555555555555555555
                                                     # 这条消息之后的更新
```

`--json` 是全局参数，三个命令都支持：`dsc messages <频道ID> --json`。

## MCP

### Streamable HTTP

#### macOS 后台运行

在项目根目录的 `.env` 中填写 `DISCORD_TOKEN`，按需修改 `MCP_PORT`（默认 8765）。首次启动时若缺少该文件，脚本会从 `.env.example` 创建空配置。请勿将真实 Token 写入示例文件。

```bash
./mcp.sh start
./mcp.sh status
./mcp.sh restart
./mcp.sh stop
```

执行 `./mcp.sh install` 注册当前用户的 LaunchAgent 并立即启动。以后每次登录 macOS 自动启动，每 2 秒检查一次 `.env` 内容。变更后重启 HTTP 服务，连接会短暂中断。配置无效时服务会停止，launchd 将定期重试。配置按每行一个 `KEY=value` 读取，可用单引号或双引号，不执行 shell 命令。

安装后，`stop` 暂停到下次登录或手动 `start`，`uninstall` 停止并取消自启。未安装时，手动启动后需用 `restart` 应用配置变更。移动项目之前先卸载，在新位置重新安装。

日志写入 `/tmp/discord-bridge-$(id -u)/service.log`。脚本在缺少可执行文件时自动编译，更新源码后请先执行 `cargo build --release`。

#### 前台运行

在配置了 `DISCORD_TOKEN` 的终端运行（更新源码后先执行 `cargo build --release`）：

```bash
./target/release/dsc mcp --http
# 自定义端口
./target/release/dsc mcp --http --port 9000
```

在同一台电脑的 MCP 客户端选择 Streamable HTTP，填写 `http://127.0.0.1:8765/mcp`（自定义端口时同步修改）。保持终端运行，按 Ctrl+C 停止。

服务仅监听 IPv4 回环地址，无独立鉴权，本机其他进程也能调用。不要直接转发到公网。采用无状态 JSON 响应，POST 通知返回 202，不提供 GET SSE 流（405）。缺少 Token 时仍可初始化和列出工具。

### stdio

`dsc mcp` 以 stdio 传输跑一个 MCP server，把同样的四个只读能力暴露成工具：

| 工具 | 参数 |
| --- | --- |
| `discord_whoami` | —（可选 `format`） |
| `discord_list_guilds` | `limit`、`all`、`format` |
| `discord_list_channels` | `guild_id`（必填）、`format` |
| `discord_read_messages` | `channel_id`（必填）、`limit`、`before`、`after`、`around`、`all`、`max`、`asc`、`format` |

`format` 为 `json` 时返回 JSON 字符串，否则返回可读表格（默认）。

客户端配置示例（token 通过 `env` 注入）：

```json
{
  "mcpServers": {
    "discord": {
      "command": "/usr/local/bin/dsc",
      "args": ["mcp"],
      "env": { "DISCORD_TOKEN": "你的token" }
    }
  }
}
```

- Claude Desktop 的配置：`~/Library/Application Support/Claude/claude_desktop_config.json`
- 命令要先按上面的方式安装好（在 PATH 里，或这里填绝对路径）
- 没配 token 也能正常启动 server；调用工具时才会返回配置指引，方便排查
- 协议版本支持 `2025-06-18` / `2025-03-26` / `2024-11-05`，按客户端版本协商

## 行为说明

- **限流**：遇到 429 会按 `retry_after` 自动等待重试（最多 4 次），5xx 也会重试；重试用尽才报错。
- **翻页**：`--all` 按 `--before` 方向逐页翻，`--max`（默认 1000）是总数上限；游标不再前进时会停止，不会死循环。
- **输出顺序**：默认最新在前，`--asc` 改成时间正序。
- **退出码**：0 正常，1 运行错误，2 缺少 `DISCORD_TOKEN`。
- 时间戳按本地时区显示。

## 注意

- token 等同于账号密码，别提交进 git、别分享给别人（改密码或开双重验证会让它失效）。
- 这里要填的是**用户 token**，不是 Bot token。
- Discord 的服务条款不鼓励自动化使用用户账号（self-bot）。本工具只做只读读取、限速友好，请自行评估风险。
