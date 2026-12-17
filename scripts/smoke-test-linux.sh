#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:$PATH"

PID=""
HEADLESS_LOG="/tmp/sysmon-smoke-headless.log"
X11_LOG="/tmp/sysmon-smoke-x11.log"

cleanup() {
    local rc=$?
    if [ -n "$PID" ] && kill -0 "$PID" 2>/dev/null; then
        kill "$PID" 2>/dev/null || true
        wait "$PID" 2>/dev/null || true
    fi
    if [ "$rc" -ne 0 ]; then
        echo ":: Smoke test failed (exit $rc). Dumping logs..." >&2
        [ -f "$HEADLESS_LOG" ] && { echo "--- $HEADLESS_LOG ---" >&2; cat "$HEADLESS_LOG" >&2; }
        [ -f "$X11_LOG" ] && { echo "--- $X11_LOG ---" >&2; cat "$X11_LOG" >&2; }
    fi
    rm -rf /tmp/sysmon-smoke-headless /tmp/sysmon-smoke-x11
    exit "$rc"
}
trap cleanup EXIT

echo ":: [1/4] Checking installed package files..."
test -x /usr/bin/sysmon-server
test -f /usr/lib/udev/rules.d/99-sysmon-uinput.rules || test -f /lib/udev/rules.d/99-sysmon-uinput.rules
test -f /usr/lib/modules-load.d/sysmon-uinput.conf
test -f /usr/share/applications/sysmon-server.desktop
test -f /usr/share/icons/hicolor/48x48/apps/sysmon-server.png

echo ":: [2/4] Checking shared libraries (DT_NEEDED + dlopen AppIndicator)..."
if ldd /usr/bin/sysmon-server | grep -q "not found"; then
    ldd /usr/bin/sysmon-server >&2
    echo "ERROR: Missing ELF dependency in /usr/bin/sysmon-server" >&2
    exit 1
fi
ldconfig -p | grep -Eq 'libayatana-appindicator3\.so\.1|libappindicator3\.so\.1'

wait_for_http() {
    local pid="$1"
    for _ in $(seq 1 30); do
        if ! kill -0 "$pid" 2>/dev/null; then
            echo "ERROR: sysmon-server exited prematurely" >&2
            return 1
        fi
        if curl -fsS http://127.0.0.1:7342/ >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.5
    done
    echo "ERROR: Timed out waiting for http://127.0.0.1:7342/" >&2
    return 1
}

echo ":: [3/4] Testing headless auto-fallback (empty DISPLAY & WAYLAND_DISPLAY)..."
rm -rf /tmp/sysmon-smoke-headless "$HEADLESS_LOG"
mkdir -p /tmp/sysmon-smoke-headless
XDG_CONFIG_HOME=/tmp/sysmon-smoke-headless DISPLAY="" WAYLAND_DISPLAY="" /usr/bin/sysmon-server >"$HEADLESS_LOG" 2>&1 &
PID=$!

wait_for_http "$PID"
sleep 2

curl -fsS http://127.0.0.1:7342/ | grep -q "SYSMON // TELEMETRY"
curl -fsS http://127.0.0.1:7342/ | grep -q "#BFC363"
curl -fsS http://127.0.0.1:7342/config | grep -q "SYSMON // CONFIG"
curl -fsS http://127.0.0.1:7342/config | grep -q "toast-region"

PNG_MAGIC=$(curl -fsS http://127.0.0.1:7342/favicon.png | od -An -tx1 -N4 | tr -d ' \n')
test "$PNG_MAGIC" = "89504e47"

curl -fsS http://127.0.0.1:7342/api/telemetry | grep -q '"cpu_usage"'

grep -q "SysMon Server v" "$HEADLESS_LOG"
grep -q "TCP Server listening on 0.0.0.0:7341" "$HEADLESS_LOG"
grep -q "UDP Controller server listening on 0.0.0.0:7339" "$HEADLESS_LOG"
grep -q "headless mode" "$HEADLESS_LOG"
if grep -q "panicked" "$HEADLESS_LOG"; then
    echo "ERROR: Panic detected in headless log" >&2
    exit 1
fi

kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
PID=""
sleep 0.5

echo ":: [4/4] Testing X11 + GTK + AppIndicator dlopen under xvfb-run..."
rm -rf /tmp/sysmon-smoke-x11 "$X11_LOG"
mkdir -p /tmp/sysmon-smoke-x11
if command -v dbus-run-session >/dev/null 2>&1; then
    XDG_CONFIG_HOME=/tmp/sysmon-smoke-x11 dbus-run-session -- xvfb-run -a /usr/bin/sysmon-server >"$X11_LOG" 2>&1 &
else
    XDG_CONFIG_HOME=/tmp/sysmon-smoke-x11 xvfb-run -a /usr/bin/sysmon-server >"$X11_LOG" 2>&1 &
fi
PID=$!

wait_for_http "$PID"
sleep 2

kill -0 "$PID"
curl -fsS http://127.0.0.1:7342/api/telemetry | grep -q '"cpu_usage"'
grep -q "TCP Server listening on 0.0.0.0:7341" "$X11_LOG"

for forbidden in "panicked" "Failed to load ayatana-appindicator3" "Failed to initialize GTK" "System tray unavailable"; do
    if grep -q "$forbidden" "$X11_LOG"; then
        echo "ERROR: Found '$forbidden' in X11 log" >&2
        exit 1
    fi
done

kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
PID=""

echo ":: All Linux smoke checks passed!"
