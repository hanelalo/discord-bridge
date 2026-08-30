use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Guild {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub owner: bool,
    #[serde(default)]
    pub permissions: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Channel {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: i32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub position: Option<i32>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub guild_id: Option<String>,
    #[serde(default)]
    pub last_message_id: Option<String>,
}

impl Channel {
    pub fn type_name(&self) -> &'static str {
        match self.kind {
            0 => "文字",
            1 => "私聊",
            2 => "语音",
            3 => "群聊",
            4 => "分类",
            5 => "公告",
            6 => "商店",
            10 => "公告帖",
            11 => "公开帖",
            12 => "私有帖",
            13 => "舞台",
            14 => "目录",
            15 => "论坛",
            16 => "媒体",
            _ => "其他",
        }
    }

    pub fn display_name(&self) -> String {
        match self.name.as_deref() {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => format!("<无名称 {}>", self.type_name()),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct User {
    pub id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub discriminator: Option<String>,
    #[serde(default)]
    pub global_name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

impl User {
    pub fn display_name(&self) -> String {
        let base = self
            .global_name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| {
                if self.username.is_empty() {
                    self.id.clone()
                } else {
                    self.username.clone()
                }
            });

        match self.discriminator.as_deref() {
            Some("0") | None => base,
            Some(d) => format!("{base}#{d}"),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Attachment {
    pub id: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub size: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    #[serde(default)]
    pub author: Option<User>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub edited_timestamp: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub embeds: Vec<serde_json::Value>,
    #[serde(default)]
    pub referenced_message: Option<Box<Message>>,
    #[serde(default)]
    pub mentions: Vec<User>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(rename = "type", default)]
    pub kind: i32,
}

impl Message {
    pub fn author_name(&self) -> String {
        self.author
            .as_ref()
            .map(User::display_name)
            .unwrap_or_else(|| "<未知用户>".to_string())
    }

    pub fn author_id(&self) -> String {
        self.author
            .as_ref()
            .map(|u| u.id.clone())
            .unwrap_or_else(|| "-".to_string())
    }
}
