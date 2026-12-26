#!/bin/bash
set -eu
umask 077
cd "$(dirname "$0")"
bin="$PWD/target/release/dsc"
state="$PWD/target/mcp"
pidfile="$state/service.pid"
logdir="/tmp/discord-bridge-$UID"
log="$logdir/service.log"

running() {
    [[ -f "$pidfile" ]] || return 1
    read -r pid port < "$pidfile" || return 1
    [[ "$pid" =~ ^[1-9][0-9]*$ && "$port" =~ ^[0-9]+$ ]] || return 1
    [[ "$(ps -ww -p "$pid" -o command=)" == "$bin mcp --http --port $port" ]]
}

show() {
    echo "运行中 PID $pid  http://127.0.0.1:$port/mcp"
}

start() {
    if running; then show; return; fi
    if [[ ! -f .env ]]; then cp .env.example .env; fi
    source ./.env
    if [[ -z "${DISCORD_TOKEN:-}" ]]; then
        echo "请先在 $PWD/.env 填写 DISCORD_TOKEN" >&2
        exit 1
    fi
    port=${MCP_PORT:-8765}
    if ! [[ "$port" =~ ^[1-9][0-9]{0,4}$ ]] || (( port > 65535 )); then
        echo "MCP_PORT 应为 1 到 65535" >&2
        exit 1
    fi
    if [[ ! -x "$bin" ]]; then cargo build --release; fi
    mkdir -p "$state" "$logdir"
    if [[ -L "$logdir" || ! -O "$logdir" || -L "$log" ]]; then
        echo "日志路径不安全：$log" >&2
        exit 1
    fi
    chmod 700 "$logdir"
    DISCORD_TOKEN="$DISCORD_TOKEN" nohup "$bin" mcp --http --port "$port" </dev/null >>"$log" 2>&1 &
    pid=$!
    for ((i=0; i<50; i++)); do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        if lsof -nP -a -p "$pid" -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then
            echo "$pid $port" > "$pidfile"
            show
            return
        fi
        sleep 0.1
    done
    kill "$pid" 2>/dev/null || true
    echo "启动失败，请查看 $log" >&2
    exit 1
}

stop() {
    if ! running; then echo "未运行"; return; fi
    kill "$pid"
    for ((i=0; i<50; i++)); do
        if ! kill -0 "$pid" 2>/dev/null; then
            unlink "$pidfile"
            echo "已停止"
            return
        fi
        sleep 0.1
    done
    echo "停止超时，PID $pid" >&2
    exit 1
}

case "${1:-}" in
    start) start ;;
    stop) stop ;;
    restart) stop; start ;;
    status) if running; then show; else echo "未运行"; fi ;;
    *) echo "用法：$0 {start|stop|restart|status}"; exit 2 ;;
esac
