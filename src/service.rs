//! CLI 和 MCP 共用的取数逻辑

use crate::client::DiscordClient;
use crate::error::AppError;
use crate::models::{Channel, Guild, Message, User};

const GUILD_PAGE: u32 = 200;
const GUILD_MAX: u32 = 200;
const MESSAGE_MAX: u32 = 100;

#[derive(Debug, Clone)]
pub struct MessageQuery {
    pub limit: u32,
    pub before: Option<String>,
    pub after: Option<String>,
    pub around: Option<String>,
    pub all: bool,
    pub max: usize,
    pub asc: bool,
}

pub async fn me(client: &DiscordClient) -> Result<User, AppError> {
    client.get("/users/@me", &[]).await
}

pub async fn guilds(
    client: &DiscordClient,
    limit: Option<u32>,
    all: bool,
) -> Result<Vec<Guild>, AppError> {
    let limit = clamp(limit.unwrap_or(GUILD_MAX), 1, GUILD_MAX, "服务器");
    if !all {
        return client
            .get("/users/@me/guilds", &[("limit", limit.to_string())])
            .await;
    }

    let mut result = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let mut query = vec![("limit", GUILD_PAGE.to_string())];
        if let Some(after) = after.as_deref() {
            query.push(("after", after.to_string()));
        }
        let batch: Vec<Guild> = client.get("/users/@me/guilds", &query).await?;
        let count = batch.len();
        if count == 0 {
            break;
        }
        let next = batch.last().unwrap().id.clone();
        result.extend(batch);
        if count < GUILD_PAGE as usize || Some(&next) == after.as_ref() {
            break;
        }
        after = Some(next);
    }
    Ok(result)
}

pub async fn channels(
    client: &DiscordClient,
    guild_id: &str,
) -> Result<Vec<Channel>, AppError> {
    client
        .get(&format!("/guilds/{guild_id}/channels"), &[])
        .await
}

pub async fn messages(
    client: &DiscordClient,
    channel_id: &str,
    query: MessageQuery,
) -> Result<Vec<Message>, AppError> {
    if query.limit == 0 {
        return Err(AppError::Usage("limit 至少为 1".to_string()));
    }
    if query.all && query.around.is_some() {
        return Err(AppError::Usage(
            "around 与 all 不能同时使用：around 以某条消息为中心向两侧取，没有明确的翻页方向。"
                .to_string(),
        ));
    }
    if query.max == 0 {
        return Err(AppError::Usage("max 至少为 1".to_string()));
    }
    let limit = clamp(query.limit, 1, MESSAGE_MAX, "消息");

    let path = format!("/channels/{channel_id}/messages");
    let mut messages = if query.all {
        paginate(client, &path, limit, &query).await?
    } else {
        let mut params = vec![("limit", limit.to_string())];
        if let Some(before) = query.before.as_deref() {
            params.push(("before", before.to_string()));
        }
        if let Some(after) = query.after.as_deref() {
            params.push(("after", after.to_string()));
        }
        if let Some(around) = query.around.as_deref() {
            params.push(("around", around.to_string()));
        }
        client.get(&path, &params).await?
    };

    sort(&mut messages, query.asc);
    Ok(messages)
}

/// 消息翻页：给了 after 就往后（更新），否则往前（更旧）
async fn paginate(
    client: &DiscordClient,
    path: &str,
    page_size: u32,
    query: &MessageQuery,
) -> Result<Vec<Message>, AppError> {
    let mut result: Vec<Message> = Vec::new();
    let mut cursor_before = query.before.clone();
    let mut cursor_after = query.after.clone();

    loop {
        let mut params = vec![("limit", page_size.to_string())];
        if let Some(before) = cursor_before.as_deref() {
            params.push(("before", before.to_string()));
        }
        if let Some(after) = cursor_after.as_deref() {
            params.push(("after", after.to_string()));
        }
        if let Some(around) = query.around.as_deref() {
            params.push(("around", around.to_string()));
        }

        let batch: Vec<Message> = client.get(path, &params).await?;
        let count = batch.len();
        if count == 0 {
            break;
        }

        // 接口返回的是最新在前，所以第一条是最新、最后一条是最旧
        let next_cursor = if cursor_after.is_some() {
            batch.first().unwrap().id.clone()
        } else {
            batch.last().unwrap().id.clone()
        };
        let previous_cursor = cursor_after.clone().or_else(|| cursor_before.clone());
        result.extend(batch);

        if count < page_size as usize || result.len() >= query.max {
            break;
        }
        if Some(&next_cursor) == previous_cursor.as_ref() {
            // 游标没有前进，继续翻只会拿到重复数据
            break;
        }
        if cursor_after.is_some() {
            cursor_after = Some(next_cursor);
        } else {
            cursor_before = Some(next_cursor);
        }
    }

    if result.len() > query.max {
        result.truncate(query.max);
        eprintln!("[提示] 已达到 max {}，结果被截断。", query.max);
    }
    Ok(result)
}

fn sort(messages: &mut [Message], ascending: bool) {
    let id_num = |m: &Message| m.id.parse::<u64>().unwrap_or(0);
    if ascending {
        messages.sort_by_key(id_num);
    } else {
        messages.sort_by_key(|m| std::cmp::Reverse(id_num(m)));
    }
}

fn clamp(value: u32, min: u32, max: u32, what: &str) -> u32 {
    if value > max {
        eprintln!("[提示] Discord 单次最多返回 {max} 条{what}，已按 {max} 条处理。");
        max
    } else if value < min {
        min
    } else {
        value
    }
}
