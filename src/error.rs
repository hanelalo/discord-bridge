use std::env;

/// 未配置 token 时的完整指引文案（退出码 2）
pub fn missing_token_help() -> String {
    let shell_hint = match env::var("SHELL").unwrap_or_default() {
        s if s.contains("zsh") => "zsh（当前 shell）",
        s if s.contains("bash") => "bash（当前 shell）",
        s if s.contains("fish") => "fish（当前 shell）",
        _ => "你的 shell",
    };

    format!(
        r#"错误：环境变量 DISCORD_TOKEN 未配置或为空

本工具使用你自己 Discord 账号的 token 调用 Discord API，所以必须先配置该环境变量。

【怎么配置】

  1) 只对当前终端窗口生效（关掉窗口就失效）：
       export DISCORD_TOKEN="你的token"

  2) 只对某一条命令生效：
       DISCORD_TOKEN="你的token" dsc guilds

  3) 永久生效（写入 shell 配置，之后新开的终端都带这个变量）：
       # {shell_hint}
       echo 'export DISCORD_TOKEN="你的token"' >> ~/.zshrc && source ~/.zshrc   # zsh
       echo 'export DISCORD_TOKEN="你的token"' >> ~/.bash_profile && source ~/.bash_profile   # bash
       # fish
       set -Ux DISCORD_TOKEN "你的token"

  注意：token 里可能含有特殊字符（! $ & . 等），建议用单引号包住整个值：
       export DISCORD_TOKEN='这里粘贴token'

【token 怎么拿】

  方法一（浏览器开发者工具，推荐）：
    1. 浏览器打开 https://discord.com/app 并登录
    2. F12（macOS: Cmd+Option+I）打开开发者工具，切到 Network（网络）面板，
       在过滤框输入 api 便于筛选
    3. 随便点进一个服务器和频道，等请求列表刷出来
    4. 点任意一条 discord.com/api/v10/... 的请求 -> Headers -> Request Headers
    5. 找到 authorization，它的值就是 token（浏览器可能默认隐藏，点一下显示）

  方法二（控制台脚本，可能随 Discord 改版失效）：
    打开 https://discord.com/app -> F12 -> Console（控制台），粘贴执行：
      (webpackChunkdiscord_app.push([[''],{{}},e=>{{m=[];for(let c in e.c)m.push(e.c[c])}}]),m)
        .find(m=>m?.exports?.default?.getToken!==void 0).exports.default.getToken()
    如果控制台报错说不允许粘贴，先输入 allow pasting 并回车。

【注意】
  - 账号 token 等同于账号密码，别发给别人、别提交进 git。
  - 修改密码或开启双重验证会让旧 token 失效，重新按上面的步骤取一次即可。
  - 这里要填的是「用户 token」，不是机器人的 Bot token。"#
    )
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{}", missing_token_help())]
    MissingToken,

    #[error("网络请求失败：{0}")]
    Request(#[from] reqwest::Error),

    #[error("读写 stdio 失败：{0}")]
    Io(#[from] std::io::Error),

    #[error("JSON 处理失败：{0}")]
    Json(#[from] serde_json::Error),

    #[error("{}", format_api(*status, *code, message, hint))]
    Api {
        status: u16,
        code: Option<i64>,
        message: String,
        hint: String,
    },

    #[error("{0}")]
    Usage(String),

    #[error("解析 Discord 返回内容失败：{0}")]
    Decode(String),
}

fn format_api(status: u16, code: Option<i64>, message: &str, hint: &str) -> String {
    let code_part = code
        .map(|c| format!("（错误码 {c}）"))
        .unwrap_or_default();
    format!(
        "Discord API 返回 {status} {code_part}\n  Discord 的提示：{message}\n  可能的原因：{hint}"
    )
}

/// 把 HTTP 状态码翻译成人话
pub fn hint_for(status: u16) -> &'static str {
    match status {
        400 => "请求参数不合法，检查 ID、limit 等参数是否填对。",
        401 => {
            "token 无效或已失效（改密码、开启双重验证都会让旧 token 失效）。\
             请重新抓取 token 后更新 DISCORD_TOKEN。"
        }
        403 => {
            "没有访问权限：账号可能不在这个服务器里，或该频道对当前账号不可见。\
             先确认 ID 对不对（MCP：discord_list_guilds / discord_list_channels；\
             CLI：dsc guilds / dsc channels <服务器ID>）。"
        }
        404 => "资源不存在：ID 写错了，或该服务器/频道已被删除。",
        405 | 429 => "触发了 Discord 限流，等一会儿再试；用 --all 全量拉取时更容易碰到。",
        _ if status >= 500 => "Discord 服务端异常，稍后重试即可。",
        _ => "未知错误，可加 --json 查看原始返回。",
    }
}

/// 解析 Discord 的错误响应体
pub fn parse_api_error(status: u16, body: &str) -> AppError {
    let trimmed = body.trim();
    let (message, code) = match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(value) => {
            let message = value
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or(trimmed)
                .to_string();
            let code = value.get("code").and_then(|v| v.as_i64());
            (message, code)
        }
        Err(_) => {
            if trimmed.starts_with('<') {
                (
                    "网关返回了 HTML 页面（通常是 Cloudflare 风控拦截，稍后再试）".to_string(),
                    None,
                )
            } else {
                (trimmed.chars().take(300).collect(), None)
            }
        }
    };
    AppError::Api {
        status,
        code,
        message,
        hint: hint_for(status).to_string(),
    }
}
