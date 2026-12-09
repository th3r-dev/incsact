#!/usr/bin/env bash
# Container e2e: builds and starts the stack, runs the stack probe (L-3..L-6), measures the
# NFRs (L-7..L-11) and writes evidence to target/evidence/. Exit code = failed checks.
#   scripts/e2e.sh          # stack + NFRs
#   scripts/e2e.sh --live   # also the fixed live set (L-1, L-2); search engines rate-limit it
set -uo pipefail
cd "$(dirname "$0")/.."
EV=target/evidence; mkdir -p "$EV"
PORT=${INCSACT_PORT:-8930}; URL="http://127.0.0.1:$PORT/mcp"
FAILS=0
row() { printf '%s %-5s %s\n' "$([ "$2" = 1 ] && echo PASS || echo FAIL)" "$1" "$3"; [ "$2" = 1 ] || FAILS=$((FAILS+1)); printf '%s\t%s\t%s\n' "$1" "${2:-0}" "$3" >> "$EV/nfr.tsv"; }
: > "$EV/nfr.tsv"

podman compose up -d --build >/dev/null 2>&1 || { echo "compose up failed"; exit 1; }
for _ in $(seq 1 50); do curl -s -o /dev/null "http://127.0.0.1:$PORT/mcp" && break; sleep 0.2; done
cargo build --release --quiet --example probe --bin incsact

./target/release/examples/probe "$URL" stack || FAILS=$((FAILS+1))
if [ "${1:-}" = "--live" ]; then ./target/release/examples/probe "$URL" live || FAILS=$((FAILS+1)); fi

# L-7 sizes
mb() { awk "BEGIN{printf \"%.1f\", $1/1048576}"; }
IMG=$(podman image inspect localhost/incsact:latest --format '{{.Size}}'); OCR=$(podman image inspect localhost/incsact-ocr:latest --format '{{.Size}}')
TMP=$(mktemp -d); podman cp "$(podman compose ps -q incsact 2>/dev/null)":/incsact "$TMP/incsact" >/dev/null 2>&1; BIN=$(stat -f %z "$TMP/incsact" 2>/dev/null || stat -c %s "$TMP/incsact"); rm -rf "$TMP"
row L-7a "$([ "$BIN" -le $((15*1048576)) ] && echo 1)" "linux binary $(mb "$BIN") MB (<= 15)"
row L-7b "$([ "$IMG" -le $((30*1048576)) ] && echo 1)" "incsact image $(mb "$IMG") MB (<= 30)"
row L-7c "$([ "$OCR" -le $((80*1048576)) ] && echo 1)" "ocr image $(mb "$OCR") MB (<= 80)"

# L-8 time from exec to accepting connections (native release binary, best of 5)
MS=$(python3 - <<'P'
import socket, subprocess, time
best = 1e9
for i in range(5):
    port = 18990 + i
    t = time.perf_counter(); p = subprocess.Popen(["target/release/incsact", "--port", str(port)], stderr=subprocess.DEVNULL)
    while True:
        try: socket.create_connection(("127.0.0.1", port), 0.05).close(); break
        except OSError: time.sleep(0.001)
    best = min(best, (time.perf_counter() - t) * 1000); p.terminate(); p.wait()
print(f"{best:.0f}")
P
)
row L-8 "$([ "$MS" -le 100 ] && echo 1)" "ready in ${MS} ms (<= 100)"

# L-9 idle memory after 10 s
sleep 10
STATS=$(podman stats --no-stream --format '{{.Name}}={{.MemUsage}}' | grep incsact- | tr '\n' ' ')
MEM=$(podman stats --no-stream --format '{{.Name}} {{.MemUsage}}' | awk '/incsact-incsact/ {print $2}')
MEMB=$(python3 -c "import re,sys; v,u=re.match(r'([\d.]+)(\w+)','$MEM').groups(); print(int(float(v)*{'B':1,'kB':1e3,'KB':1e3,'MB':1e6,'MiB':1048576,'GB':1e9,'GiB':1073741824}[u]))")
row L-9 "$([ "$MEMB" -le $((20*1048576)) ] && echo 1)" "incsact idle $MEM (<= 20 MB); stack: $STATS"

# L-10 hardening
H=$(podman inspect "$(podman compose ps -q incsact 2>/dev/null)" --format '{{.Config.User}}|{{.HostConfig.ReadonlyRootfs}}|{{.HostConfig.CapDrop}}|{{json .HostConfig.PortBindings}}')
PUB=$(podman ps --format '{{.Names}} {{.Ports}}' | grep incsact- | grep -c '0.0.0.0\|:::' )
echo "$H" | grep -q '^10001:10001|true|' && [ "$PUB" = 0 ] && OK=1 || OK=0
row L-10 "$OK" "incsact user|ro|caps|ports = $H; services published on all interfaces: $PUB"

# L-11 what the browser sidecar can reach (A9)
PW=$(podman compose ps -q playwright 2>/dev/null)
reach() { podman exec "$PW" node -e "fetch('$1',{signal:AbortSignal.timeout(3000)}).then(r=>console.log('reachable '+r.status)).catch(e=>console.log('unreachable'))" 2>/dev/null; }
O=$(reach http://ocr:8080/healthz); M=$(reach http://169.254.169.254/); I=$(reach http://incsact:8930/mcp)
row L-11 "$([ "$O" = unreachable ] && echo 1)" "browser->ocr: $O; browser->metadata: $M; browser->incsact: $I"

python3 -c "import json; rows=[dict(zip(('id','pass','detail'), l.rstrip('\n').split('\t'))) for l in open('$EV/nfr.tsv')]; [r.update(passed=r.pop('pass')=='1') for r in rows]; json.dump(rows, open('$EV/nfr.json','w'), indent=2, ensure_ascii=False)"
echo "$FAILS failed"; exit "$FAILS"
