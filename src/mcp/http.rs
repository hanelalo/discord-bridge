use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::Value;
use tokio::net::TcpListener;

use super::{error, handle, AppError, Incoming, SUPPORTED_VERSIONS};

pub async fn serve_http(port: u16) -> Result<(), AppError> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let addr = listener.local_addr()?;
    eprintln!("MCP HTTP http://{addr}/mcp");
    axum::serve(listener, router(addr.port())).await?;
    Ok(())
}

fn router(port: u16) -> Router {
    Router::new()
        .route("/mcp", post(dispatch))
        .layer(middleware::from_fn_with_state(port, validate))
}

async fn validate(State(port): State<u16>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    let suffix = if port == 80 {
        String::new()
    } else {
        format!(":{port}")
    };
    if (host != format!("127.0.0.1{suffix}") && host != format!("localhost{suffix}"))
        || headers
            .get_all(header::ORIGIN)
            .iter()
            .any(|origin| origin != format!("http://{host}").as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if headers
        .get_all("mcp-protocol-version")
        .iter()
        .any(|v| !SUPPORTED_VERSIONS.iter().any(|s| v == *s))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    next.run(req).await
}

async fn dispatch(Json(body): Json<Value>) -> Response {
    let invalid = || {
        (
            StatusCode::BAD_REQUEST,
            Json(error(Value::Null, -32600, "无效的 JSON-RPC 请求".into())),
        )
            .into_response()
    };
    if body["jsonrpc"] != "2.0"
        || body
            .get("id")
            .is_some_and(|id| !(id.is_string() || id.is_i64() || id.is_u64()))
    {
        return invalid();
    }
    if body.get("method").is_none()
        && body.get("id").is_some()
        && (body.get("result").is_some() ^ body["error"].is_object())
    {
        return StatusCode::ACCEPTED.into_response();
    }
    let Ok(request) = serde_json::from_value::<Incoming>(body) else {
        return invalid();
    };
    match handle(request).await {
        Some(reply) => Json(reply).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

#[cfg(test)]
#[tokio::test]
async fn http_round_trip() {
    use serde_json::json;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}/mcp");
    let server = tokio::spawn(async move {
        axum::serve(listener, router(addr.port())).await.unwrap();
    });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = || {
        client
            .post(&url)
            .header("accept", "application/json, text/event-stream")
    };
    for method in ["initialize", "tools/list"] {
        let response = post().json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"protocolVersion":"2025-06-18"}})).send().await.unwrap();
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(body["id"], 1);
        if method == "initialize" {
            assert_eq!(body["result"]["protocolVersion"], "2025-06-18");
        } else {
            assert_eq!(body["result"]["tools"].as_array().unwrap().len(), 4);
        }
    }
    let notification = post()
        .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .send()
        .await
        .unwrap();
    assert_eq!(notification.status(), 202);
    assert!(notification.bytes().await.unwrap().is_empty());
    assert_eq!(client.get(&url).send().await.unwrap().status(), 405);
    for (header, value, status) in [
        ("origin", "https://example.org", 403),
        ("host", "example.org", 403),
        ("mcp-protocol-version", "unknown", 400),
    ] {
        assert_eq!(
            post().header(header, value).send().await.unwrap().status(),
            status
        );
    }
    server.abort();
}
