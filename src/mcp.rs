//! MCP server（stdio 和 Streamable HTTP，JSON-RPC 2.0）
//!
//! 只暴露只读工具：查看账号、服务器、频道、消息。

mod http;
pub use http::serve_http;

use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::client::DiscordClient;
use crate::error::AppError;
use crate::{output, service};

const PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const SERVER_NAME: &str = "discord-bridge";
const INSTRUCTIONS: &str = "\
只读 Discord 数据：先看 discord_whoami 确认 token 可用，再用 discord_list_guilds 拿服务器 ID，\
discord_list_channels 拿频道 ID，最后用 discord_read_messages 读消息（默认最新，\
--before 方向即 before 参数拉历史）。";

pub async fn serve_stdio() -> Result<(), AppError> {
    let mut reader = BufReader::new(io::stdin());
    let mut stdout = io::stdout();
    let mut line = String::new();

    loop {
        line.clear();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            break; // stdin 关闭，正常退出
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let incoming: Incoming = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(err) => {
                send(
                    &mut stdout,
                    &error(Value::Null, -32700, format!("JSON 解析失败：{err}")),
                )
                .await?;
                continue;
            }
        };

        if let Some(response) = handle(incoming).await {
            send(&mut stdout, &response).await?;
        }
    }
    Ok(())
}

async fn send(stdout: &mut io::Stdout, payload: &Value) -> Result<(), AppError> {
    let mut text = serde_json::to_string(payload)?;
    text.push('\n');
    stdout.write_all(text.as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct Incoming {
    #[allow(dead_code)]
    #[serde(default)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

async fn handle(request: Incoming) -> Option<Value> {
    let id = match request.id.clone() {
        Some(id) => id,
        // 通知（没有 id）不回包
        None => return None,
    };
    let params = request.params.clone().unwrap_or_else(|| json!({}));

    match request.method.as_str() {
        "initialize" => Some(ok(id, initialize_result(&params))),
        "ping" => Some(ok(id, json!({}))),
        "tools/list" => Some(ok(id, json!({ "tools": tools() }))),
        "tools/call" => Some(ok(id, call_tool(&params).await)),
        // 有些客户端会探测这两个，给空列表更省事
        "resources/list" => Some(ok(id, json!({ "resources": [] }))),
        "prompts/list" => Some(ok(id, json!({ "prompts": [] }))),
        other => Some(error(id, -32601, format!("不支持的方法：{other}"))),
    }
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i32, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

fn initialize_result(params: &Value) -> Value {
    let requested = params
        .get("protocolVersion")
        .and_then(|v| v.as_str())
        .unwrap_or(PROTOCOL_VERSION);
    let version = if SUPPORTED_VERSIONS.contains(&requested) {
        requested.to_string()
    } else {
        eprintln!("[提示] 客户端协议版本 {requested} 未支持，按 {PROTOCOL_VERSION} 处理");
        PROTOCOL_VERSION.to_string()
    };

    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": {
            "name": SERVER_NAME,
            "version": env!("CARGO_PKG_VERSION"),
        },
        "instructions": INSTRUCTIONS,
    })
}

fn tools() -> Vec<Value> {
    let format_prop = || {
        json!({
            "type": "string",
            "enum": ["text", "json"],
            "description": "输出格式：text（默认，人类可读表格）或 json",
        })
    };

    vec![
        json!({
            "name": "discord_whoami",
            "description": "校验 DISCORD_TOKEN 是否可用，返回当前账号信息。列不出服务器或读不到消息时，先用它排查。",
            "inputSchema": {
                "type": "object",
                "properties": { "format": format_prop() },
            },
        }),
        json!({
            "name": "discord_list_guilds",
            "description": "列出当前账号加入的所有服务器，返回服务器 ID 和名称。后续查频道要用到这里的 ID。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 200,
                        "description": "最多返回多少个服务器，默认 200（单次上限）",
                    },
                    "all": {
                        "type": "boolean",
                        "description": "为 true 时自动翻页拉全（服务器超过 200 个时用）",
                    },
                    "format": format_prop(),
                },
            },
        }),
        json!({
            "name": "discord_list_channels",
            "description": "列出指定服务器下的所有可见频道（按分类归组，含文字/语音/论坛等类型）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "guild_id": {
                        "type": "string",
                        "description": "服务器 ID，从 discord_list_guilds 获取",
                    },
                    "format": format_prop(),
                },
                "required": ["guild_id"],
            },
        }),
        json!({
            "name": "discord_read_messages",
            "description": "读取指定频道的消息。不带 before/after 时返回最新的消息；传 before 可以往更早的历史翻；传 after 取该消息之后的更新。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "channel_id": {
                        "type": "string",
                        "description": "频道 ID，从 discord_list_channels 获取",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "单次拉取条数，默认 25（单次上限 100）",
                    },
                    "before": {
                        "type": "string",
                        "description": "只取该消息 ID 之前的消息（拉历史用这个）",
                    },
                    "after": {
                        "type": "string",
                        "description": "只取该消息 ID 之后的消息",
                    },
                    "around": {
                        "type": "string",
                        "description": "以该消息 ID 为中心向两侧取；不能和 all 一起用",
                    },
                    "all": {
                        "type": "boolean",
                        "description": "为 true 时自动往前翻页，尽量拉全",
                    },
                    "max": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "all 为 true 时最多拉多少条，默认 1000",
                    },
                    "asc": {
                        "type": "boolean",
                        "description": "为 true 时按时间正序输出，默认最新在前",
                    },
                    "format": format_prop(),
                },
                "required": ["channel_id"],
            },
        }),
    ]
}

async fn call_tool(params: &Value) -> Value {
    let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));

    match dispatch(name, &arguments).await {
        Ok(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
        Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
    }
}

async fn dispatch(name: &str, args: &Value) -> Result<String, String> {
    // token 每次调用时读取：没配也能正常启动 server，错误信息直接回给调用方
    let client = DiscordClient::from_env().map_err(|err| err.to_string())?;
    let json = opt_str(args, "format")?.as_deref() == Some("json");

    match name {
        "discord_whoami" => {
            let user = service::me(&client).await.map_err(|e| e.to_string())?;
            Ok(output::me(&user, json))
        }
        "discord_list_guilds" => {
            let limit = opt_u32(args, "limit")?;
            let all = opt_bool(args, "all")?;
            let guilds = service::guilds(&client, limit, all)
                .await
                .map_err(|e| e.to_string())?;
            Ok(output::guilds(&guilds, json))
        }
        "discord_list_channels" => {
            let guild_id = req_str(args, "guild_id")?;
            let channels = service::channels(&client, &guild_id)
                .await
                .map_err(|e| e.to_string())?;
            Ok(output::channels(&guild_id, &channels, json))
        }
        "discord_read_messages" => {
            let channel_id = req_str(args, "channel_id")?;
            let query = service::MessageQuery {
                limit: opt_u32(args, "limit")?.unwrap_or(25),
                before: opt_str(args, "before")?,
                after: opt_str(args, "after")?,
                around: opt_str(args, "around")?,
                all: opt_bool(args, "all")?,
                max: opt_u32(args, "max")?.map(|m| m as usize).unwrap_or(1000),
                asc: opt_bool(args, "asc")?,
            };
            let messages = service::messages(&client, &channel_id, query)
                .await
                .map_err(|e| e.to_string())?;
            Ok(output::messages(&channel_id, &messages, json))
        }
        other => Err(format!(
            "未知工具：{other}。可用工具：discord_whoami、discord_list_guilds、\
discord_list_channels、discord_read_messages"
        )),
    }
}

fn req_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("缺少必填参数：{key}"))
}

fn opt_str(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(Some)
            .ok_or_else(|| format!("参数 {key} 需要是字符串")),
    }
}

fn opt_u32(args: &Value, key: &str) -> Result<Option<u32>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|n| *n <= u32::MAX as u64)
            .map(|n| n as u32)
            .map(Some)
            .ok_or_else(|| format!("参数 {key} 需要是非负整数")),
    }
}

fn opt_bool(args: &Value, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(other) => Err(format!("参数 {key} 需要是布尔值，收到 {other}")),
    }
}
