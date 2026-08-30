use std::time::Duration;

use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, RETRY_AFTER};
use reqwest::StatusCode;
use serde::de::DeserializeOwned;

use crate::error::{parse_api_error, AppError};

const API_BASE: &str = "https://discord.com/api/v10";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MAX_RETRIES: u32 = 4;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

pub struct DiscordClient {
    http: reqwest::Client,
    token: String,
}

impl DiscordClient {
    /// 从环境变量 DISCORD_TOKEN 读取 token
    pub fn from_env() -> Result<Self, AppError> {
        let raw = std::env::var("DISCORD_TOKEN").map_err(|_| AppError::MissingToken)?;
        let token = raw.trim().to_string();
        if token.is_empty() {
            return Err(AppError::MissingToken);
        }
        if token.starts_with("Bot ") {
            eprintln!("[提示] 检测到 Bot token：机器人账号看到的服务器/频道与普通账号不同，\
且无法读取用户视角的消息历史。确认要用机器人请忽略本提示。");
        }
        Ok(Self::new(token))
    }

    fn new(token: String) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .expect("构造 HTTP client 失败");
        Self { http, token }
    }

    /// 带查询串的 GET，返回反序列化后的数据；429/5xx 会自动重试
    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, AppError> {
        let response = self.send(path, query).await?;
        let body = response.text().await?;
        serde_json::from_str::<T>(&body).map_err(|err| {
            AppError::Decode(format!("{err}；原始返回前 300 字符：{}", head(&body, 300)))
        })
    }

    async fn send(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<reqwest::Response, AppError> {
        let url = format!("{API_BASE}{path}");
        let mut attempt = 0u32;

        loop {
            let mut url = reqwest::Url::parse(&url)
                .map_err(|err| AppError::Decode(format!("URL 非法：{err}")))?;
            if !query.is_empty() {
                let mut pairs = url.query_pairs_mut();
                for (key, value) in query {
                    pairs.append_pair(key, value);
                }
            }

            let response = self
                .http
                .get(url)
                .header(AUTHORIZATION, &self.token)
                .header(ACCEPT, "*/*")
                .header(ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9")
                .send()
                .await?;

            let status = response.status();
            if status.is_success() {
                return Ok(response);
            }

            let retry_after_header = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<f64>().ok());
            let body = response.text().await.unwrap_or_default();

            let is_rate_limit = status == StatusCode::TOO_MANY_REQUESTS;
            if is_rate_limit || status.is_server_error() {
                attempt += 1;
                if attempt > MAX_RETRIES {
                    return Err(parse_api_error(status.as_u16(), &body));
                }
                let wait = parse_retry_after(&body)
                    .or(retry_after_header)
                    .unwrap_or(if is_rate_limit { 2.0 } else { 1.5 })
                    .clamp(0.5, 60.0);
                eprintln!(
                    "[提示] Discord 返回 {status}，{wait:.1} 秒后重试（第 {attempt}/{MAX_RETRIES} 次）"
                );
                tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                continue;
            }

            return Err(parse_api_error(status.as_u16(), &body));
        }
    }
}

fn parse_retry_after(body: &str) -> Option<f64> {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("retry_after").and_then(|r| r.as_f64()))
}

fn head(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}
