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

label=local.discord-bridge.mcp
domain="gui/$UID"
plist="$HOME/Library/LaunchAgents/$label.plist"

# Read only the two supported settings. Never execute .env as a shell script.
config() {
    local line value key
    DISCORD_TOKEN=''
    port=8765
    [[ -f .env ]] || return 1
    while IFS= read -r line || [[ -n "$line" ]]; do
        line=${line%$'\r'}
        [[ "$line" =~ ^[[:space:]]*(export[[:space:]]+)?(DISCORD_TOKEN|MCP_PORT)=(.*)$ ]] || continue
        key=${BASH_REMATCH[2]}
        value=${BASH_REMATCH[3]}
        case "$value" in
            \'*\'|\"*\") value=${value:1:${#value}-2} ;;
            \'*|\"*) return 1 ;;
        esac
        if [[ "$key" == DISCORD_TOKEN ]]; then DISCORD_TOKEN=$value; else port=$value; fi
    done < .env
    [[ -n "$DISCORD_TOKEN" && "$port" =~ ^[1-9][0-9]{0,4}$ ]] && (( port <= 65535 ))
}

prepare() {
    if [[ ! -f .env && ${1:-} != watch ]]; then cp .env.example .env; fi
    config || { echo "请检查 .env 的 DISCORD_TOKEN 和 MCP_PORT" >&2; exit 1; }
    if [[ ! -x "$bin" ]]; then cargo build --release; fi
    mkdir -p "$state" "$logdir"
    if [[ -L "$logdir" || ! -O "$logdir" || -L "$log" ]]; then
        echo "日志路径不安全：$log" >&2
        exit 1
    fi
    chmod 700 "$logdir"
}

loaded() {
    launchctl print "$domain/$label" >/dev/null 2>&1
}

start() {
    if running; then show; return; fi
    prepare
    if [[ -f "$plist" ]]; then
        loaded || launchctl bootstrap "$domain" "$plist"
        for ((i=0; i<100; i++)); do
            if running && lsof -nP -a -p "$pid" -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then show; return; fi
            sleep 0.1
        done
        echo "启动超时，请查看 $log" >&2
        exit 1
    fi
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
    if loaded; then
        launchctl bootout "$domain/$label"
        for ((i=0; i<50; i++)); do
            if ! running; then echo "已停止"; return; fi
            sleep 0.1
        done
    fi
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

watch_service() {
    prepare watch
    exec >>"$log" 2>&1
    trap 'exit 0' TERM INT
    trap 'if [[ -n "${child:-}" ]]; then kill "$child" 2>/dev/null || true; wait "$child" || true; fi' EXIT
    while true; do
        snapshot=$(<.env)
        config || { echo "配置无效，等待 launchd 重试"; exit 1; }
        DISCORD_TOKEN="$DISCORD_TOKEN" "$bin" mcp --http --port "$port" &
        child=$!
        echo "$child $port" > "$pidfile"
        while kill -0 "$child" 2>/dev/null; do
            sleep 2
            if [[ ! -f .env || "$(<.env)" != "$snapshot" ]]; then
                echo ".env 已变更，重新加载"
                kill "$child" 2>/dev/null || true
                wait "$child" || true
                child=''
                break
            fi
        done
        if [[ -n "$child" ]]; then exit 1; fi
    done
}

install_agent() {
    prepare
    mkdir -p "${plist%/*}"
    local tmp
    tmp=$(mktemp "$plist.XXXXXX")
    echo '{}' > "$tmp"
    plutil -convert xml1 "$tmp"
    plutil -insert Label -string "$label" "$tmp"
    plutil -insert ProgramArguments -array "$tmp"
    plutil -insert ProgramArguments.0 -string "$PWD/mcp.sh" "$tmp"
    plutil -insert ProgramArguments.1 -string watch "$tmp"
    plutil -insert RunAtLoad -bool true "$tmp"
    plutil -insert KeepAlive -bool true "$tmp"
    plutil -lint "$tmp"
    mv "$tmp" "$plist"
    stop
    start
}

case "${1:-}" in
    install) install_agent ;;
    uninstall) stop; if [[ -f "$plist" ]]; then unlink "$plist"; fi ;;
    watch) watch_service ;;
    start) start ;;
    stop) stop ;;
    restart) stop; start ;;
    status) if running; then show; else echo "未运行"; fi ;;
    *) echo "用法：$0 {install|uninstall|start|stop|restart|status}"; exit 2 ;;
esac
