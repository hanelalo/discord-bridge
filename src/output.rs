use std::collections::HashMap;
use std::fmt::Write as _;

use chrono::{DateTime, Local};
use serde::Serialize;

use crate::models::{Channel, Guild, Message, User};

fn to_json<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|err| format!("序列化失败：{err}"))
}

pub fn me(user: &User, json: bool) -> String {
    if json {
        return to_json(user);
    }
    let mut out = String::new();
    let _ = writeln!(out, "token 可用，当前账号：");
    let _ = writeln!(out, "  用户ID:     {}", user.id);
    let _ = writeln!(out, "  用户名:     {}", user.username);
    let _ = writeln!(out, "  显示名:     {}", user.display_name());
    if let Some(email) = user.email.as_ref().filter(|e| !e.is_empty()) {
        let _ = writeln!(out, "  邮箱:       {email}");
    }
    out
}

pub fn guilds(guilds: &[Guild], json: bool) -> String {
    if json {
        return to_json(guilds);
    }
    let mut out = String::new();
    if guilds.is_empty() {
        let _ = writeln!(
            out,
            "没有获取到任何服务器：账号可能还没加入服务器，或 token 对应的账号不对。"
        );
        return out;
    }

    let _ = writeln!(out, "共 {} 个服务器\n", guilds.len());
    let _ = writeln!(out, "{} {} 名称", pad("服务器ID", 21), pad("所有者", 6));
    for guild in guilds {
        let _ = writeln!(
            out,
            "{} {} {}",
            pad(&guild.id, 21),
            pad(if guild.owner { "是" } else { "-" }, 6),
            guild.name
        );
    }
    let _ = writeln!(out, "\n下一步：dsc channels <服务器ID>");
    out
}

pub fn channels(guild_id: &str, channels: &[Channel], json: bool) -> String {
    if json {
        return to_json(channels);
    }
    let mut out = String::new();
    if channels.is_empty() {
        let _ = writeln!(
            out,
            "服务器 {guild_id} 下没有可见频道（可能 ID 有误或账号无权限）。"
        );
        return out;
    }

    let _ = writeln!(out, "服务器 {guild_id}，共 {} 个可见频道\n", channels.len());
    let _ = writeln!(out, "{} {} 名称", pad("频道ID", 21), pad("类型", 6));

    let position = |c: &&Channel| c.position.unwrap_or(0);

    let mut categories: Vec<&Channel> = channels.iter().filter(|c| c.kind == 4).collect();
    categories.sort_by_key(position);

    let mut children: HashMap<&str, Vec<&Channel>> = HashMap::new();
    let mut orphans: Vec<&Channel> = Vec::new();
    for channel in channels.iter().filter(|c| c.kind != 4) {
        match channel.parent_id.as_deref() {
            Some(parent) => children.entry(parent).or_default().push(channel),
            None => orphans.push(channel),
        }
    }

    for category in categories {
        let _ = writeln!(out, "\n[分类] {}", category.display_name());
        let kids = children.entry(category.id.as_str()).or_default();
        kids.sort_by_key(position);
        if kids.is_empty() {
            let _ = writeln!(out, "  （该分类下没有可见频道）");
        } else {
            for channel in kids {
                push_channel(&mut out, channel, true);
            }
        }
    }

    if !orphans.is_empty() {
        orphans.sort_by_key(position);
        let _ = writeln!(out, "\n[未归类]");
        for channel in orphans {
            push_channel(&mut out, channel, true);
        }
    }
    let _ = writeln!(out, "\n下一步：dsc messages <频道ID>");
    out
}

fn push_channel(out: &mut String, channel: &Channel, indent: bool) {
    let prefix = if indent { "  " } else { "" };
    let topic = channel
        .topic
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| format!("  | {}", truncate(t, 60)))
        .unwrap_or_default();
    let _ = writeln!(
        out,
        "{prefix}{} {} {}{}",
        pad(&channel.id, 21),
        pad(channel.type_name(), 6),
        channel.display_name(),
        topic
    );
}

pub fn messages(channel_id: &str, messages: &[Message], json: bool) -> String {
    if json {
        return to_json(messages);
    }
    let mut out = String::new();
    if messages.is_empty() {
        let _ = writeln!(
            out,
            "频道 {channel_id} 没有拉到消息：可能该频道没有消息，或当前位置已到历史尽头。"
        );
        return out;
    }

    let _ = writeln!(out, "频道 {channel_id}，共 {} 条消息\n", messages.len());
    for message in messages {
        let _ = writeln!(
            out,
            "[{}] {} ({})  消息ID={}{}{}",
            format_time(message.timestamp.as_deref()),
            message.author_name(),
            message.author_id(),
            message.id,
            if message.pinned { "  [置顶]" } else { "" },
            if message.edited_timestamp.is_some() {
                "  [已编辑]"
            } else {
                ""
            },
        );

        if let Some(reply) = message.referenced_message.as_ref() {
            let _ = writeln!(
                out,
                "  ↳ 回复 {}: {}",
                reply.author_name(),
                truncate(&reply.content.replace('\n', " "), 80)
            );
        }

        if message.content.trim().is_empty() {
            let _ = writeln!(out, "  <无文本内容>");
        } else {
            for line in message.content.lines() {
                let _ = writeln!(out, "  {line}");
            }
        }

        for attachment in &message.attachments {
            let _ = writeln!(
                out,
                "  [附件] {} ({}) {}",
                attachment.filename,
                human_size(attachment.size),
                attachment.url
            );
        }
        if !message.embeds.is_empty() {
            let _ = writeln!(out, "  [嵌入] {} 个嵌入内容", message.embeds.len());
        }
        if !message.mentions.is_empty() {
            let names: Vec<String> = message.mentions.iter().map(User::display_name).collect();
            let _ = writeln!(out, "  [提及] {}", names.join(", "));
        }
        let _ = writeln!(out);
    }

    let oldest = messages
        .iter()
        .min_by_key(|m| m.id.parse::<u64>().unwrap_or(0))
        .map(|m| m.id.as_str())
        .unwrap_or_default();
    if !oldest.is_empty() {
        let _ = writeln!(
            out,
            "继续往更早的历史拉：dsc messages {channel_id} --before {oldest}"
        );
    }
    out
}

/// 按终端显示宽度补空格（中日韩字符占两列）
fn pad(text: &str, width: usize) -> String {
    let shown: usize = text
        .chars()
        .map(|c| if is_wide(c) { 2 } else { 1 })
        .sum();
    let spaces = width.saturating_sub(shown);
    format!("{text}{}", " ".repeat(spaces))
}

fn is_wide(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{115F}'
        | '\u{2E80}'..='\u{A4CF}'
        | '\u{AC00}'..='\u{D7A3}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE6F}'
        | '\u{FF00}'..='\u{FF60}'
        | '\u{FFE0}'..='\u{FFE6}'
        | '\u{20000}'..='\u{3FFFD}'
    )
}

fn format_time(raw: Option<&str>) -> String {
    match raw.and_then(|s| DateTime::parse_from_rfc3339(s).ok()) {
        Some(time) => time
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string(),
        None => raw.unwrap_or("未知时间").to_string(),
    }
}

fn truncate(text: &str, max: usize) -> String {
    let mut result: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        result.push('…');
    }
    result
}

fn human_size(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    }
}
