#!/usr/bin/env bash
# P0B-19 automated acceptance tests for the forward demo.
#
# Uses only local fabricated/synthetic data and fake/real engine binaries; no
# network and no Exness credentials. Requires a built aiges-worker (and, for
# the synthetic flow test, the ewmac_synthetic_demo example). Set
# AIGES_WORKER_BIN and AIGES_SYNTHETIC_DEMO_BIN if they are not in
# <repo>/target/debug.
#
# Fabricated prices are created only in temporary DBs by
# tools/demo/fabricate_demo_h1.py and are clearly labeled there as NOT real
# market data; they exist solely to exercise the real forward/API code paths.

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
SH="$SCRIPT_DIR/ewmac-forward.sh"
UTIL="$SCRIPT_DIR/ewmac_forward_util.py"
CHECK="$SCRIPT_DIR/check-ewmac-forward-config.py"
FAB="$SCRIPT_DIR/fabricate_demo_h1.py"
CAL="$ROOT/config/venue_calendar.exness_v0_4.toml"

PASS=0
FAIL=0
SKIP=0

ok() { echo "PASS: $*"; PASS=$((PASS + 1)); }
bad() { echo "FAIL: $*"; FAIL=$((FAIL + 1)); }
skip() { echo "SKIP: $*"; SKIP=$((SKIP + 1)); }

resolve_bin() {
  local env_var="$1" fallback="$2"
  local val="${!env_var:-}"
  if [ -n "$val" ]; then
    printf '%s' "$val"
  elif [ -x "$fallback" ]; then
    printf '%s' "$fallback"
  elif command -v "$(basename "$fallback")" >/dev/null 2>&1; then
    command -v "$(basename "$fallback")"
  fi
}

WORKER="$(resolve_bin AIGES_WORKER_BIN "$ROOT/target/debug/aiges-worker")"
EXAMPLE_BIN="$(resolve_bin AIGES_SYNTHETIC_DEMO_BIN "$ROOT/target/debug/examples/ewmac_synthetic_demo")"
if [ -z "$EXAMPLE_BIN" ] && [ -n "$WORKER" ] && [ -x "$(dirname "$WORKER")/examples/ewmac_synthetic_demo" ]; then
  EXAMPLE_BIN="$(dirname "$WORKER")/examples/ewmac_synthetic_demo"
fi

PREREG="${P0B19_PREREG:-$ROOT/docs/research/preregistration/ewmac-16-64-v1.toml}"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/p0b19-test.XXXXXX")"
LAYAR_PID=""
cleanup() {
  if [ -n "$LAYAR_PID" ] && kill -0 "$LAYAR_PID" 2>/dev/null; then
    kill "$LAYAR_PID" 2>/dev/null || true
    wait "$LAYAR_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

cd "$ROOT" || exit 1

echo "== P0B-19 acceptance tests =="
echo "root=$ROOT"
echo "worker=${WORKER:-MISSING}"
echo "example=${EXAMPLE_BIN:-MISSING}"
echo "prereg=$PREREG"
echo "tmp=$TMP"
echo

# --- Test 1: config equals preregistration per field; one changed number fails.
if [ -f "$PREREG" ]; then
  OUT="$(python3 "$CHECK" --config-dir "$ROOT/config" --repo-root "$ROOT" --prereg "$PREREG" 2>&1)"
  RC=$?
  if [ "$RC" -eq 0 ] && printf '%s' "$OUT" | grep -q '^CONFIG_CHECK_OK$'; then
    ok "config checker passes against preregistration (exit 0)"
  else
    bad "config checker baseline failed (exit $RC): $OUT"
  fi

  cp -R "$ROOT/config" "$TMP/config-mut"
  python3 - "$TMP/config-mut/instrument_specs.exness_fx_major_v0_1.toml" <<'PY'
import sys
from pathlib import Path
p = Path(sys.argv[1])
text = p.read_text(encoding="utf-8")
old = 'tick_size = "0.00001"'
new = 'tick_size = "0.00002"'
assert old in text, "expected tick_size value not found"
p.write_text(text.replace(old, new, 1), encoding="utf-8")
PY
  OUT="$(python3 "$CHECK" --config-dir "$TMP/config-mut" --repo-root "$ROOT" --prereg "$PREREG" 2>&1)"
  RC=$?
  if [ "$RC" -eq 1 ] && printf '%s' "$OUT" | grep -q 'EURUSD.tick_size'; then
    ok "changing one instrument number fails the checker (exit 1, EURUSD.tick_size)"
  else
    bad "one-number mutation was not rejected as expected (exit $RC): $OUT"
  fi
else
  skip "preregistration TOML not present at $PREREG; config equality test skipped"
fi

OUT="$(python3 "$UTIL" validate-config --config-dir "$ROOT/config" --repo-root "$ROOT" 2>&1)"
RC=$?
if [ "$RC" -eq 0 ] && printf '%s' "$OUT" | grep -q '^CONFIG_STRUCTURE_OK$'; then
  ok "structural config validation passes (exit 0)"
else
  bad "structural config validation failed (exit $RC): $OUT"
fi

# --- Test 1b: end-utc = last trading day D whose 00:00 UTC decision time has been reached.
check_end_utc() {
  local now="$1" expected="$2" out rc
  out="$(python3 "$UTIL" end-utc --calendar "$CAL" --instrument EURUSD --now "$now" 2>&1)"
  rc=$?
  if [ "$rc" -eq 0 ] && [ "$out" = "${expected}T00:00:00Z" ]; then
    ok "end-utc at $now -> $out"
  else
    bad "end-utc at $now expected ${expected}T00:00:00Z got rc=$rc out=$out"
  fi
}
check_end_utc "2026-12-29T17:42:00Z" "2026-12-29"
check_end_utc "2026-12-26T12:00:00Z" "2026-12-24"
check_end_utc "2027-01-01T12:00:00Z" "2026-12-31"
check_end_utc "2027-01-03T23:59:00Z" "2026-12-31"
check_end_utc "2027-01-04T00:00:00Z" "2027-01-04"

# --- Fake worker used for refusal, success, and failure-path tests.
cat >"$TMP/fake-worker.sh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$1" >>"${FAKE_WORKER_LOG:?}"
if [ "$1" = "submit-job" ] && [ -n "${FAKE_WORKER_ARGS_FILE:-}" ]; then
  printf '%s\n' "$@" >"$FAKE_WORKER_ARGS_FILE"
fi
if [ "$1" = "daemon" ]; then
  if [ -n "${FAKE_WORKER_PWD_FILE:-}" ]; then
    pwd >"$FAKE_WORKER_PWD_FILE"
  fi
  if [ -n "${FAKE_WORKER_DAEMON_PID_FILE:-}" ]; then
    printf '%s\n' "$$" >"$FAKE_WORKER_DAEMON_PID_FILE"
  fi
  if [ -n "${FAKE_WORKER_STOP_FILE:-}" ]; then
    for _ in $(seq 1 300); do
      [ -e "$FAKE_WORKER_STOP_FILE" ] && exit 0
      sleep 0.1
    done
    exit 0
  fi
  sleep 2
  exit 0
fi
if [ "$1" = "stop-daemon" ]; then
  if [ -n "${FAKE_WORKER_STOP_FILE:-}" ]; then
    : >"$FAKE_WORKER_STOP_FILE"
  fi
  exit 0
fi
if [ -n "${FAKE_FAIL_ON:-}" ] && [ "$1" = "$FAKE_FAIL_ON" ]; then
  echo "fake worker failure on $1" >&2
  exit "${FAKE_FAIL_CODE:-7}"
fi
case "$1" in
  submit-job)
    if [ -n "${FAKE_WORKER_JOB_ID:-}" ]; then
      printf '{"job_id":"%s"}\n' "$FAKE_WORKER_JOB_ID"
    fi
    ;;
  job-status)
    if [ -n "${FAKE_WORKER_JOB_STATUS:-}" ]; then
      printf '{"job":{"status":"%s"}}\n' "$FAKE_WORKER_JOB_STATUS"
    fi
    ;;
esac
exit 0
EOF
chmod +x "$TMP/fake-worker.sh"

# --- Test 2: ambil without --data-asli refuses with no engine/network call.
OUT="$(AIGES_WORKER_BIN="$TMP/fake-worker.sh" FAKE_WORKER_LOG="$TMP/ambil-calls.log" \
  "$SH" ambil --db-dir "$TMP/ambil-db" 2>&1)"
RC=$?
if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -q -- '--data-asli' \
  && [ ! -e "$TMP/ambil-calls.log" ] && [ ! -e "$TMP/ambil-db" ]; then
  ok "ambil without --data-asli refuses (exit $RC), no worker call, no DB folder"
else
  bad "ambil refusal failed: exit=$RC out=$OUT calls=$(ls -A "$TMP/ambil-calls.log" 2>/dev/null)"
fi

if [ -z "$WORKER" ] || [ ! -x "$WORKER" ]; then
  bad "aiges-worker binary missing; cannot run siapkan/hitung/layar tests"
else
  # --- Test 3a: existing DB is refused and left untouched.
  mkdir -p "$TMP/exists-db"
  printf 'placeholder' >"$TMP/exists-db/aiges.sqlite"
  OUT="$(AIGES_WORKER_BIN="$WORKER" "$SH" siapkan --db-dir "$TMP/exists-db" 2>&1)"
  RC=$?
  CONTENT="$(cat "$TMP/exists-db/aiges.sqlite")"
  if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -q 'DB already exists' \
    && [ "$CONTENT" = "placeholder" ]; then
    ok "siapkan refuses existing DB (exit $RC) and does not modify it"
  else
    bad "existing DB refusal failed: exit=$RC content=$CONTENT out=$OUT"
  fi

  # --- Test 3b: forbidden folder under ~/.local/share/AIGES with a DB.
  mkdir -p "$TMP/home/.local/share/AIGES/demo"
  printf 'placeholder' >"$TMP/home/.local/share/AIGES/demo/aiges.sqlite"
  OUT="$(HOME="$TMP/home" AIGES_WORKER_BIN="$WORKER" \
    "$SH" status --db-dir "$TMP/home/.local/share/AIGES/demo" 2>&1)"
  RC=$?
  CONTENT="$(cat "$TMP/home/.local/share/AIGES/demo/aiges.sqlite")"
  COUNT="$(find "$TMP/home/.local/share/AIGES/demo" -maxdepth 1 -type f | wc -l)"
  if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -q 'refusing DB folder' \
    && [ "$CONTENT" = "placeholder" ] && [ "$COUNT" -eq 1 ]; then
    ok "forbidden folder with existing DB refuses (exit $RC) and deletes nothing"
  else
    bad "forbidden folder refusal failed: exit=$RC count=$COUNT content=$CONTENT out=$OUT"
  fi

  # --- Happy siapkan + status on a new DB.
  OUT="$(AIGES_WORKER_BIN="$WORKER" "$SH" siapkan --db-dir "$TMP/ok-db" 2>&1)"
  RC=$?
  if [ "$RC" -eq 0 ] && [ -f "$TMP/ok-db/aiges.sqlite" ]; then
    TEAM_OUT="$("$WORKER" team-list --db "$TMP/ok-db/aiges.sqlite" 2>&1)"
    TEAM_RC=$?
    if [ "$TEAM_RC" -eq 0 ] && printf '%s' "$TEAM_OUT" | grep -q 'demo-research'; then
      ok "siapkan creates DB and research team (exit 0)"
    else
      bad "team-list after siapkan failed: exit=$TEAM_RC out=$TEAM_OUT"
    fi
  else
    bad "siapkan happy path failed: exit=$RC out=$OUT"
  fi
  OUT="$(AIGES_WORKER_BIN="$WORKER" "$SH" status --db-dir "$TMP/ok-db" 2>&1)"
  RC=$?
  if [ "$RC" -eq 0 ] && printf '%s' "$OUT" | grep -q 'RINGKASAN DEMO EWMAC FORWARD' \
    && printf '%s' "$OUT" | grep -q 'BUKAN bukti edge' \
    && printf '%s' "$OUT" | grep -q 'Nol sinyal adalah hasil yang sah'; then
    ok "status on empty DB exits 0 with honest disclaimer"
  else
    bad "status on empty DB failed: exit=$RC out=$OUT"
  fi

  # --- Test 3c: broken config stops before any engine step.
  cp -R "$ROOT/config" "$TMP/config-broken"
  python3 - "$TMP/config-broken/ewmac_forward_swap_full.toml" <<'PY'
import sys
from pathlib import Path
p = Path(sys.argv[1])
text = p.read_text(encoding="utf-8")
old = 'swap_mode = "full"'
new = 'swap_mode = "rusak"'
assert old in text, "expected swap_mode full not found"
p.write_text(text.replace(old, new, 1), encoding="utf-8")
PY
  OUT="$(AIGES_WORKER_BIN="$TMP/fake-worker.sh" FAKE_WORKER_LOG="$TMP/broken-calls.log" \
    AIGES_EWMAC_CONFIG_DIR="$TMP/config-broken" \
    "$SH" hitung --db-dir "$TMP/ok-db" 2>&1)"
  RC=$?
  if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -q 'no engine step was run' \
    && [ ! -e "$TMP/broken-calls.log" ] \
    && grep -q 'CONFIG_ERROR: ewmac_forward_swap_full.toml: swap_mode must be' "$TMP/ok-db/ewmac-forward.log"; then
    ok "broken config stops hitung (exit $RC), no engine step, logged"
  else
    bad "broken config path failed: exit=$RC out=$OUT calls=$(ls -A "$TMP/broken-calls.log" 2>/dev/null)"
  fi

  # --- Test 3c-bis: ambil with --data-asli passes calendar_config_path v0.4,
  # leaves no backfill-runtime folder, and stops on the first failed submit
  # (fake worker; no network).
  OUT="$(AIGES_WORKER_BIN="$TMP/fake-worker.sh" FAKE_WORKER_LOG="$TMP/ambil-real-calls.log" \
    FAKE_FAIL_ON=submit-job FAKE_FAIL_CODE=9 \
    FAKE_WORKER_PWD_FILE="$TMP/ambil-daemon-cwd" \
    FAKE_WORKER_ARGS_FILE="$TMP/ambil-submit-args" \
    FAKE_WORKER_STOP_FILE="$TMP/ambil-fail-stop" \
    "$SH" ambil --db-dir "$TMP/ok-db" --data-asli 2>&1)"
  RC=$?
  DAEMON_CWD="$(cat "$TMP/ambil-daemon-cwd" 2>/dev/null || true)"
  CALLS="$(cat "$TMP/ambil-real-calls.log" 2>/dev/null || true)"
  SUBMIT_ARGS="$(cat "$TMP/ambil-submit-args" 2>/dev/null || true)"
  if [ "$RC" -ne 0 ] && [ ! -e "$TMP/ok-db/backfill-runtime" ] \
    && [ "$DAEMON_CWD" = "$ROOT" ] \
    && printf '%s' "$CALLS" | grep -q '^daemon$' \
    && printf '%s' "$CALLS" | grep -q '^submit-job$' \
    && printf '%s' "$CALLS" | grep -q '^stop-daemon$' \
    && printf '%s' "$SUBMIT_ARGS" | grep -q '"calendar_config_path"' \
    && printf '%s' "$SUBMIT_ARGS" | grep -q 'config/venue_calendar.exness_v0_4.toml' \
    && printf '%s' "$OUT" | grep -q 'FAILED: submit-job'; then
    ok "ambil --data-asli passes calendar_config_path v0.4, no runtime folder, stops on failed submit (exit $RC)"
  else
    bad "ambil --data-asli failure path failed: exit=$RC cwd=[$DAEMON_CWD] calls=[$CALLS] args=[$SUBMIT_ARGS] out=$OUT"
  fi

  # --- Test 3c-ter: ambil success path (F4): all 7 pairs SUCCEEDED, exit 0,
  # cleanup stops the fake daemon before the completion message.
  OUT="$(AIGES_WORKER_BIN="$TMP/fake-worker.sh" FAKE_WORKER_LOG="$TMP/ambil-ok-calls.log" \
    FAKE_WORKER_JOB_ID="fake-job-1" FAKE_WORKER_JOB_STATUS=SUCCEEDED \
    FAKE_WORKER_PWD_FILE="$TMP/ambil-ok-cwd" \
    FAKE_WORKER_ARGS_FILE="$TMP/ambil-ok-submit-args" \
    FAKE_WORKER_DAEMON_PID_FILE="$TMP/ambil-ok-daemon.pid" \
    FAKE_WORKER_STOP_FILE="$TMP/ambil-ok-stop" \
    "$SH" ambil --db-dir "$TMP/ok-db" --data-asli 2>&1)"
  RC=$?
  CALLS="$(cat "$TMP/ambil-ok-calls.log" 2>/dev/null || true)"
  SUBMITS="$(printf '%s\n' "$CALLS" | grep -c '^submit-job$' || true)"
  STATUSES="$(printf '%s\n' "$CALLS" | grep -c '^job-status$' || true)"
  STOPS="$(printf '%s\n' "$CALLS" | grep -c '^stop-daemon$' || true)"
  OK_PID="$(cat "$TMP/ambil-ok-daemon.pid" 2>/dev/null || true)"
  DAEMON_ALIVE=0
  if [ -n "$OK_PID" ] && kill -0 "$OK_PID" 2>/dev/null; then
    DAEMON_ALIVE=1
    kill "$OK_PID" 2>/dev/null || true
  fi
  OK_ARGS="$(cat "$TMP/ambil-ok-submit-args" 2>/dev/null || true)"
  if [ "$RC" -eq 0 ] \
    && printf '%s' "$OUT" | grep -q 'ambil selesai: 7 pair backfill SUCCEEDED' \
    && ! printf '%s' "$OUT" | grep -q 'unbound variable' \
    && [ "$SUBMITS" -eq 7 ] && [ "$STATUSES" -eq 7 ] && [ "$STOPS" -ge 1 ] \
    && [ -n "$OK_PID" ] && [ "$DAEMON_ALIVE" -eq 0 ] \
    && [ ! -e "$TMP/ok-db/backfill-runtime" ] \
    && printf '%s' "$OK_ARGS" | grep -q 'config/venue_calendar.exness_v0_4.toml'; then
    ok "ambil --data-asli success path exits 0, 7 pairs SUCCEEDED, daemon stopped by cleanup (F4)"
  else
    bad "ambil success path failed: exit=$RC submits=$SUBMITS statuses=$STATUSES stops=$STOPS pid=[$OK_PID] alive=$DAEMON_ALIVE out=$OUT"
  fi

  # --- Test 3d: engine failure stops immediately, no next step.
  OUT="$(AIGES_WORKER_BIN="$TMP/fake-worker.sh" FAKE_WORKER_LOG="$TMP/fail-siapkan-calls.log" \
    FAKE_FAIL_ON=team-register FAKE_FAIL_CODE=7 \
    "$SH" siapkan --db-dir "$TMP/fail-siapkan-db" 2>&1)"
  RC=$?
  CALLS="$(cat "$TMP/fail-siapkan-calls.log" 2>/dev/null || true)"
  if [ "$RC" -eq 7 ] && [ "$CALLS" = "team-register" ] \
    && printf '%s' "$OUT" | grep -q 'FAILED exit=7'; then
    ok "engine failure on siapkan stops (exit 7) before team-start"
  else
    bad "engine failure on siapkan failed: exit=$RC calls=[$CALLS] out=$OUT"
  fi

  # --- Test 3e (F6): H1 freshness precheck before any engine step.
  END_UTC="$(python3 "$UTIL" end-utc --calendar "$CAL" --instrument EURUSD)"
  python3 "$FAB" --db "$TMP/ok-db/aiges.sqlite" --calendar "$CAL" \
    --end-utc "$END_UTC" --mode minimal >>"$TMP/fabricate.log" 2>&1
  FAB_RC=$?
  OUT="$(python3 "$UTIL" check-h1 --db "$TMP/ok-db/aiges.sqlite" --end-utc "$END_UTC" 2>&1)"
  RC=$?
  if [ "$FAB_RC" -eq 0 ] && [ "$RC" -eq 0 ] && printf '%s' "$OUT" | grep -q '^H1_FRESH_OK$'; then
    ok "check-h1 passes when all 7 pairs have bid+ask bars up to end-utc ($END_UTC)"
  else
    bad "check-h1 sufficient-data test failed: fab=$FAB_RC rc=$RC out=$OUT"
  fi

  OUT="$(AIGES_WORKER_BIN="$WORKER" "$SH" siapkan --db-dir "$TMP/short-db" 2>&1)"
  SHORT_RC=$?
  python3 "$FAB" --db "$TMP/short-db/aiges.sqlite" --calendar "$CAL" \
    --end-utc "$END_UTC" --mode minimal --short-pair GBPUSD >>"$TMP/fabricate.log" 2>&1
  SHORT_FAB_RC=$?
  OUT="$(AIGES_WORKER_BIN="$TMP/fake-worker.sh" FAKE_WORKER_LOG="$TMP/short-calls.log" \
    "$SH" hitung --db-dir "$TMP/short-db" 2>&1)"
  RC=$?
  SHORT_COUNTS="$(python3 "$UTIL" counts --db "$TMP/short-db/aiges.sqlite")"
  SHORT_DEC="$(printf '%s' "$SHORT_COUNTS" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_decisions"])')"
  SHORT_ACC="$(printf '%s' "$SHORT_COUNTS" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_account_decisions"])')"
  if [ "$SHORT_RC" -eq 0 ] && [ "$SHORT_FAB_RC" -eq 0 ] && [ "$RC" -ne 0 ] \
    && printf '%s' "$OUT" | grep -q 'GBPUSD last H1 bid bar ends at' \
    && printf '%s' "$OUT" | grep -q 'before end-utc' \
    && printf '%s' "$OUT" | grep -q -- 'ambil --data-asli' \
    && [ ! -e "$TMP/short-calls.log" ] \
    && [ "$SHORT_DEC" -eq 0 ] && [ "$SHORT_ACC" -eq 0 ]; then
    ok "hitung stops before any engine step when one pair is short by 1h (exit $RC, GBPUSD named, 0 strategy rows)"
  else
    bad "F6 short-data test failed: rc=$RC dec=$SHORT_DEC acc=$SHORT_ACC out=$OUT calls=$(ls -A "$TMP/short-calls.log" 2>/dev/null)"
  fi

  OUT="$(AIGES_WORKER_BIN="$TMP/fake-worker.sh" FAKE_WORKER_LOG="$TMP/fail-hitung-calls.log" \
    FAKE_FAIL_ON=derive-daily-bars FAKE_FAIL_CODE=5 \
    "$SH" hitung --db-dir "$TMP/ok-db" 2>&1)"
  RC=$?
  CALLS="$(cat "$TMP/fail-hitung-calls.log" 2>/dev/null || true)"
  if [ "$RC" -eq 5 ] && [ "$CALLS" = "derive-daily-bars" ] \
    && printf '%s' "$OUT" | grep -q 'FAILED exit=5'; then
    ok "engine failure on hitung stops (exit 5) before run-ewmac"
  else
    bad "engine failure on hitung failed: exit=$RC calls=[$CALLS] out=$OUT"
  fi

  # --- Test 3f (criterion 2): real binary hitung accepts forward config on a
  # temp DB with fabricated real-labeled H1 history; every decision before
  # 2027-01-04 has activation_role=pre_activation_replay.
  OUT="$(AIGES_WORKER_BIN="$WORKER" "$SH" siapkan --db-dir "$TMP/forward-db" 2>&1)"
  FWD_SETUP_RC=$?
  python3 "$FAB" --db "$TMP/forward-db/aiges.sqlite" --calendar "$CAL" \
    --end-utc "$END_UTC" --mode history >>"$TMP/fabricate.log" 2>&1
  FWD_FAB_RC=$?
  OUT="$(AIGES_WORKER_BIN="$WORKER" "$SH" hitung --db-dir "$TMP/forward-db" 2>&1)"
  RC=$?
  ROLE_CHECK="$(python3 - "$TMP/forward-db/aiges.sqlite" <<'PY'
import json, sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
rows = conn.execute(
    "SELECT decision_time, payload_json, data_origin FROM strategy_decisions"
).fetchall()
fs = "2027-01-04T00:00:00"
bad_roles = []
roles = {}
origins = set()
for dt, payload, origin in rows:
    origins.add(origin)
    try:
        p = json.loads(payload)
    except Exception:
        p = {}
    role = p.get("activation_role", "(missing)")
    roles[role] = roles.get(role, 0) + 1
    if dt < fs and role != "pre_activation_replay":
        bad_roles.append((dt, role))
runs = conn.execute("SELECT count(*) FROM strategy_runs").fetchone()[0]
trials = conn.execute("SELECT count(*) FROM strategy_trials").fetchone()[0]
print(json.dumps({
    "decisions": len(rows),
    "runs": runs,
    "trials": trials,
    "roles": roles,
    "origins": sorted(origins),
    "bad_roles": len(bad_roles),
}))
PY
)"
  ROLE_RC=$?
  if [ "$FWD_SETUP_RC" -eq 0 ] && [ "$FWD_FAB_RC" -eq 0 ] && [ "$RC" -eq 0 ] && [ "$ROLE_RC" -eq 0 ] \
    && printf '%s' "$ROLE_CHECK" | python3 -c '
import json, sys
d = json.load(sys.stdin)
assert d["decisions"] > 0, d
assert d["runs"] == 14, d
assert d["trials"] == 2, d
assert d["bad_roles"] == 0, d
assert d["roles"] == {"pre_activation_replay": d["decisions"]}, d
assert d["origins"] == ["reconstructed_historical"], d
'; then
    ok "real hitung forward on fabricated real-labeled DB: exit 0, all $ROLE_CHECK decisions pre_activation_replay before 2027-01-04"
  else
    bad "real hitung forward test failed: setup=$FWD_SETUP_RC fab=$FWD_FAB_RC rc=$RC roles=$ROLE_CHECK out=$OUT"
  fi

  if [ "$RC" -eq 0 ] && [ -f "$TMP/forward-db/aiges.sqlite" ]; then
    SUMMARY="$(python3 "$UTIL" summary --db "$TMP/forward-db/aiges.sqlite" 2>&1)"
    if printf '%s' "$SUMMARY" | grep -q 'pre_activation_replay' \
      && printf '%s' "$SUMMARY" | grep -q 'BUKAN bukti edge' \
      && printf '%s' "$SUMMARY" | grep -q 'REJECT swap penuh:'; then
      ok "summary reports pre_activation_replay role and honest disclaimers"
    else
      bad "summary after forward hitung missing expected lines: $SUMMARY"
    fi

    # --- Test 3g (criterion 3): real binary layar serves / and /v1/signals.
    PORT="$(python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"
    AIGES_WORKER_BIN="$WORKER" "$SH" layar --db-dir "$TMP/forward-db" --port "$PORT" \
      >"$TMP/layar.out" 2>&1 &
    LAYAR_PID=$!
    ROOT_CODE="000"
    for _ in $(seq 1 100); do
      ROOT_CODE="$(curl -s -o "$TMP/layar-root.body" -w '%{http_code}' \
        "http://127.0.0.1:$PORT/" 2>/dev/null || true)"
      [ "$ROOT_CODE" = "200" ] && break
      kill -0 "$LAYAR_PID" 2>/dev/null || break
      sleep 0.1
    done
    SIG_CODE="$(curl -s -o "$TMP/layar-signals.body" -w '%{http_code}' \
      "http://127.0.0.1:$PORT/v1/signals" 2>/dev/null || true)"
    kill "$LAYAR_PID" 2>/dev/null || true
    wait "$LAYAR_PID" 2>/dev/null || true
    LAYAR_PID=""
    SIG_JSON_OK=0
    if python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$TMP/layar-signals.body" 2>/dev/null; then
      SIG_JSON_OK=1
    fi
    if [ "$ROOT_CODE" = "200" ] && [ "$SIG_CODE" = "200" ] && [ "$SIG_JSON_OK" -eq 1 ] \
      && grep -q 'AIGES Signals' "$TMP/layar-root.body"; then
      ok "real layar serves / and /v1/signals from forward DB (HTTP 200, JSON)"
    else
      bad "layar test failed: root=$ROOT_CODE signals=$SIG_CODE json=$SIG_JSON_OK out=$(cat "$TMP/layar.out" 2>/dev/null | tail -n 5)"
    fi
  fi
fi

# --- Test 4: synthetic flow twice; decision count must not increase.
if [ -z "$EXAMPLE_BIN" ] || [ ! -x "$EXAMPLE_BIN" ]; then
  bad "ewmac_synthetic_demo binary missing; cannot run synthetic flow test"
elif [ -z "$WORKER" ] || [ ! -x "$WORKER" ]; then
  bad "aiges-worker binary missing; cannot run synthetic flow test"
else
  OUT="$("$EXAMPLE_BIN" --output-dir "$TMP/synth-demo" 2>&1)"
  RC=$?
  SYNTH_DB="$TMP/synth-demo/ewmac_demo.sqlite"
  if [ "$RC" -eq 0 ] && [ -f "$SYNTH_DB" ]; then
    BEFORE="$(python3 "$UTIL" counts --db "$SYNTH_DB")"
    mkdir -p "$TMP/synth-rerun"
    cp "$SYNTH_DB" "$TMP/synth-rerun/aiges.sqlite"
    RERUN_DB="$TMP/synth-rerun/aiges.sqlite"
    RERUN_RC=0
    for _ in 1 2; do
      "$WORKER" run-ewmac \
        --db "$RERUN_DB" \
        --config "$ROOT/config/ewmac_demo_swap_zero.toml" \
        --instrument EURUSD \
        --end-utc 2025-01-24T00:00:00Z \
        --team demo-research >>"$TMP/synth-rerun.log" 2>&1 || RERUN_RC=$?
    done
    AFTER="$(python3 "$UTIL" counts --db "$RERUN_DB")"
    DEC_BEFORE="$(printf '%s' "$BEFORE" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_decisions"])')"
    DEC_AFTER="$(printf '%s' "$AFTER" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_decisions"])')"
    ACC_BEFORE="$(printf '%s' "$BEFORE" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_account_decisions"])')"
    ACC_AFTER="$(printf '%s' "$AFTER" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_account_decisions"])')"
    RUNS_BEFORE="$(printf '%s' "$BEFORE" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_runs"])')"
    RUNS_AFTER="$(printf '%s' "$AFTER" | python3 -c 'import json,sys; print(json.load(sys.stdin)["strategy_runs"])')"
    if [ "$RERUN_RC" -eq 0 ] && [ "$DEC_BEFORE" -gt 0 ] \
      && [ "$DEC_AFTER" = "$DEC_BEFORE" ] && [ "$ACC_AFTER" = "$ACC_BEFORE" ] \
      && [ "$RUNS_AFTER" = "$((RUNS_BEFORE + 2))" ]; then
      ok "synthetic flow run twice: decisions $DEC_BEFORE->$DEC_AFTER, account decisions $ACC_BEFORE->$ACC_AFTER unchanged, runs $RUNS_BEFORE->$RUNS_AFTER"
    else
      bad "synthetic rerun check failed: rc=$RERUN_RC before=$BEFORE after=$AFTER"
    fi
    SUMMARY="$(python3 "$UTIL" summary --db "$RERUN_DB" 2>&1)"
    if printf '%s' "$SUMMARY" | grep -q 'BUKAN bukti edge' \
      && printf '%s' "$SUMMARY" | grep -q 'REJECT swap penuh:'; then
      ok "summary separates decisions and reports full-swap REJECT honestly"
    else
      bad "summary missing honest disclaimer or full-swap REJECT: $SUMMARY"
    fi
  else
    bad "ewmac_synthetic_demo failed: exit=$RC out=$OUT"
  fi
fi

# --- Syntax check and optional shellcheck.
if bash -n "$SH" 2>/dev/null; then
  ok "bash -n syntax check passes"
else
  bad "bash -n failed"
fi
if command -v shellcheck >/dev/null 2>&1; then
  OUT="$(shellcheck "$SH" 2>&1)"
  RC=$?
  if [ "$RC" -eq 0 ]; then
    ok "shellcheck clean"
  else
    bad "shellcheck findings (exit $RC): $OUT"
  fi
else
  skip "shellcheck not available; not run (bash -n passed)"
fi

echo
echo "== SUMMARY: PASS=$PASS FAIL=$FAIL SKIP=$SKIP =="
[ "$FAIL" -eq 0 ]
