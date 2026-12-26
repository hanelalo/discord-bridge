mod client;
mod error;
mod mcp;
mod models;
mod output;
mod service;

use clap::{Parser, Subcommand};

use client::DiscordClient;
use error::AppError;
use service::MessageQuery;

const EXAMPLES: &str = "\
示例：
  dsc me                                   校验 token 是否可用
  dsc guilds                               列出加入的服务器
  dsc guilds --all                         服务器很多时自动翻页
  dsc channels 123456789012345678          列出该服务器的频道
  dsc messages 987654321098765432          该频道最新 25 条消息
  dsc messages 987654321098765432 -n 100   最新 100 条（上限 100）
  dsc messages 987654321098765432 --before 555555555555555555
                                           拉取这条消息之前的历史
  dsc messages 987654321098765432 --all --max 500 --asc
                                           往前翻页最多拉 500 条，按时间正序输出
  dsc mcp --http                           http://127.0.0.1:8765/mcp
  dsc mcp                                  以 MCP server 跑起来（stdio）

输出：默认人类可读格式；加 --json 输出 JSON，方便管道处理。
环境变量：DISCORD_TOKEN（你的 Discord 账号 token）";

#[derive(Parser, Debug)]
#[command(
    name = "dsc",
    version,
    about = "用你的 Discord 账号 token 查看服务器、频道和消息（CLI + MCP）",
    after_help = EXAMPLES
)]
struct Cli {
    #[command(subcommand)]
    command: Command,

    /// 以 JSON 格式输出（便于配合 jq / 脚本处理）
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 校验 token 是否可用，并查看当前账号信息
    Me,

    /// 列出当前账号加入的所有服务器
    #[command(aliases = ["servers", "guild", "g"])]
    Guilds {
        /// 返回条数（1-200，默认 200）
        #[arg(short = 'n', long)]
        limit: Option<u32>,

        /// 自动翻页拉全（服务器很多时用）
        #[arg(long)]
        all: bool,
    },

    /// 列出指定服务器下的所有频道
    #[command(aliases = ["channel", "ch", "c"])]
    Channels {
        /// 服务器 ID（用 dsc guilds 查看）
        guild: String,
    },

    /// 拉取指定频道的消息（默认最新，配合 --before 拉历史）
    #[command(aliases = ["message", "msgs", "msg", "m"])]
    Messages {
        /// 频道 ID（用 dsc channels <服务器ID> 查看）
        channel: String,

        /// 单次拉取条数（1-100，默认 25）
        #[arg(short = 'n', long, default_value_t = 25)]
        limit: u32,

        /// 拉取该消息 ID 之前的历史消息
        #[arg(long, value_name = "MESSAGE_ID")]
        before: Option<String>,

        /// 拉取该消息 ID 之后的消息
        #[arg(long, value_name = "MESSAGE_ID")]
        after: Option<String>,

        /// 以该消息 ID 为中心向两侧拉取
        #[arg(long, value_name = "MESSAGE_ID")]
        around: Option<String>,

        /// 自动往前翻页，尽量拉全
        #[arg(long)]
        all: bool,

        /// --all 时最多拉取多少条（默认 1000）
        #[arg(long, default_value_t = 1000)]
        max: usize,

        /// 按时间正序输出（默认最新在前）
        #[arg(long)]
        asc: bool,
    },

    /// 以 MCP server 模式运行（默认 stdio，可选 HTTP），供支持 MCP 的客户端调用
    #[command(aliases = ["mcp-server", "serve"])]
    Mcp {
        /// 使用本机 Streamable HTTP，端点为 /mcp
        #[arg(long)]
        http: bool,
        /// HTTP 监听端口
        #[arg(long, requires = "http", default_value_t = 8765)]
        port: u16,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli).await {
        match err {
            AppError::MissingToken => {
                eprintln!("{err}");
                std::process::exit(2);
            }
            other => {
                use std::error::Error as _;
                eprintln!("错误：{other}");
                let mut source = other.source();
                while let Some(cause) = source {
                    eprintln!("  原因：{cause}");
                    source = cause.source();
                }
                std::process::exit(1);
            }
        }
    }
}

async fn run(cli: Cli) -> Result<(), AppError> {
    let json = cli.json;
    match cli.command {
        Command::Mcp { http: true, port } => mcp::serve_http(port).await,
        Command::Mcp { .. } => mcp::serve_stdio().await,

        Command::Me => {
            let client = DiscordClient::from_env()?;
            let user = service::me(&client).await?;
            print!("{}", output::me(&user, json));
            Ok(())
        }

        Command::Guilds { limit, all } => {
            let client = DiscordClient::from_env()?;
            let guilds = service::guilds(&client, limit, all).await?;
            print!("{}", output::guilds(&guilds, json));
            Ok(())
        }

        Command::Channels { guild } => {
            let client = DiscordClient::from_env()?;
            let channels = service::channels(&client, &guild).await?;
            print!("{}", output::channels(&guild, &channels, json));
            Ok(())
        }

        Command::Messages {
            channel,
            limit,
            before,
            after,
            around,
            all,
            max,
            asc,
        } => {
            let query = MessageQuery {
                limit,
                before,
                after,
                around,
                all,
                max,
                asc,
            };
            let client = DiscordClient::from_env()?;
            let messages = service::messages(&client, &channel, query).await?;
            print!("{}", output::messages(&channel, &messages, json));
            Ok(())
        }
    }
}
