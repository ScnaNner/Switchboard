#!/bin/bash
set -eu
dir=$(mktemp -d "$PWD/build/test.XXXXXX")
app=""
cleanup() {
    if [[ -n "$app" ]]; then
        kill -TERM "$app" 2>/dev/null || true
        wait "$app" 2>/dev/null || true
    fi
    rm -rf -- "$dir"
}
trap cleanup EXIT
export SWITCHBOARD_SMOKE=1
export SWITCHBOARD_CONFIG="$dir/config.toml"
ports=$(/usr/bin/ruby -rsocket -e 'a,b=2.times.map { TCPServer.new("127.0.0.1",0) }; puts [a,b].map { |s| s.addr[1] }.join(" ")')
read -r proxy target <<< "$ports"
printf 'version=1\n[proxy]\nlisten_port=%s\n' "$proxy" > "$SWITCHBOARD_CONFIG"
if [[ "${BURST:-0}" == "1" ]]; then set -- "$@" --console; fi
build/Switchboard.app/Contents/MacOS/Switchboard "$@" &
app=$!
sleep 2
ps -o pid,rss,%cpu,comm -p "$app"
sed -n '/pub const DEMO:/,/^"#;/p' rust-core/src/config.rs | sed "1d;\$d;s/8787/$target/g" >> "$SWITCHBOARD_CONFIG"
if [[ "${BURST:-0}" == "1" ]]; then
    sed -i '' "s/echo 'Worker online'/echo 'Worker online'; jot 100000/" "$SWITCHBOARD_CONFIG"
fi
sleep 2
curl -fsS --max-time 10 -H 'Host: studio.localhost' "http://127.0.0.1:$proxy/" | grep 'Hello from Switchboard'
children=$(pgrep -P "$app")
sleep 1
ps -o pid,rss,%cpu,comm -p "$app"
kill -TERM "$app"
wait "$app"
app=""
for child in $children; do
    if kill -0 "$child" 2>/dev/null; then echo "Leaked child $child"; exit 1; fi
done
echo "Shutdown verified"
