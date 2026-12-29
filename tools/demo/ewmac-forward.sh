#!/usr/bin/env bash
# P0B-19: one-command EWMAC forward demo on real Exness data (7 pairs).
#
# Steps:
#   siapkan  new DB + active research team (refuses existing DB)
#   ambil    H1 bid/ask backfill via the existing engine job/daemon path
#            (requires explicit --data-asli; refuses without network calls)
#   hitung   derive daily bars (calendar v0.4) + EWMAC forward (full and zero swap)
#   layar    read-only API + Signals screen (serve-api; P14-07)
#   status   honest summary from the strategy tables
#
# This script never deletes data, never stores credentials, and never opens
# an order path. Not evidence of edge. Zero signals is a valid result.

set -Eeuo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
UTIL="$SCRIPT_DIR/ewmac_forward_util.py"
CHECK="$SCRIPT_DIR/check-ewmac-forward-config.py"

DB_NAME="aiges.sqlite"
TEAM_ID="demo-research"
PAIRS=(EURUSD GBPUSD USDJPY AUDUSD USDCAD USDCHF NZDUSD)
FROM_UTC="2025-10-01T00:00:00Z"

STEP=""
DB_DIR=""
DB_DIR_ABS=""
DB_FILE=""
LOG_FILE=""
DATA_ASLI=0
PORT="8787"
BIN=""
DAEMON_PID=""

usage() {
  cat <<'EOF'
Usage: tools/demo/ewmac-forward.sh <step> --db-dir <DIR> [options]

Steps:
  siapkan   Create a new DB and an active research team.
  ambil     Backfill H1 bid/ask for the 7 pairs (one pair at a time).
            Requires --data-asli. Without it this step refuses and makes
            no engine or network call.
  hitung    Derive daily bars with calendar v0.4, then run EWMAC forward
            for swap full and swap zero, and print the honest summary.
  layar     Serve the read-only API and Signals screen (serve-api).
  status    Print replay/forward counts, ABSTAIN reasons, full-swap REJECT.

Options:
  --db-dir DIR   Folder for aiges.sqlite and the log (required).
  --data-asli    Explicit confirmation to use real provider data (ambil).
  --port PORT    Port for layar (default 8787; binds 127.0.0.1).
  --log FILE     Log file (default <db-dir>/ewmac-forward.log).
  -h, --help     Show this help.

Environment:
  AIGES_WORKER_BIN  Path to aiges-worker binary (default: repo target/debug
                    or PATH).
  AIGES_EWMAC_CONFIG_DIR  Config folder (default: <repo>/config).
  EWMAC_JOB_POLL_TIMEOUT  Seconds to wait for each backfill job (default 3600).

The script never deletes anything and refuses a DB folder under
~/.local/share/AIGES that already contains a database.
EOF
}

die() {
  echo "ERROR: $*" >&2
  exit 1
}

log() {
  local line
  line="[$(date -u +%Y-%m-%dT%H:%M:%SZ)] $*"
  if [ -n "$LOG_FILE" ]; then
    printf '%s\n' "$line" | tee -a "$LOG_FILE" >&2
  else
    printf '%s\n' "$line" >&2
  fi
}

abs_path() {
  python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$1"
}

resolve_worker() {
  if [ -n "${AIGES_WORKER_BIN:-}" ]; then
    BIN="$AIGES_WORKER_BIN"
  elif [ -x "$ROOT/target/debug/aiges-worker" ]; then
    BIN="$ROOT/target/debug/aiges-worker"
  elif command -v aiges-worker >/dev/null 2>&1; then
    BIN="$(command -v aiges-worker)"
  else
    die "aiges-worker binary not found; set AIGES_WORKER_BIN"
  fi
  [ -x "$BIN" ] || die "aiges-worker binary is not executable: $BIN"
}

setup_log() {
  if [ -z "$LOG_FILE" ]; then
    LOG_FILE="$DB_DIR_ABS/ewmac-forward.log"
  fi
  touch "$LOG_FILE" 2>/dev/null || die "cannot write log file: $LOG_FILE"
}

require_db() {
  [ -f "$DB_FILE" ] || die "database not found: $DB_FILE (run siapkan first)"
}

cleanup_ambil() {
  if [ -n "${DAEMON_PID:-}" ] && kill -0 "$DAEMON_PID" 2>/dev/null; then
    "$BIN" stop-daemon --data-dir "$DB_DIR_ABS" >>"$LOG_FILE" 2>&1 || true
    wait "$DAEMON_PID" 2>/dev/null || true
  fi
  DAEMON_PID=""
}

run_logged() {
  log "RUN: $*"
  local rc=0
  "$@" >>"$LOG_FILE" 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then
    log "FAILED exit=$rc: $*"
    tail -n 25 "$LOG_FILE" >&2 || true
    exit "$rc"
  fi
}

check_not_forbidden_existing_db() {
  local forbidden
  forbidden="$(abs_path "$HOME/.local/share/AIGES")"
  case "$DB_DIR_ABS/" in
    "$forbidden"/*)
      if [ -d "$DB_DIR_ABS" ] && find "$DB_DIR_ABS" -maxdepth 1 -type f \
        \( -name '*.sqlite' -o -name '*.sqlite3' -o -name '*.db' \) 2>/dev/null | grep -q .; then
        die "refusing DB folder under $HOME/.local/share/AIGES that already contains a DB: $DB_DIR_ABS"
      fi
      ;;
  esac
}

step_siapkan() {
  if [ -e "$DB_FILE" ]; then
    die "DB already exists: $DB_FILE (siapkan never overwrites or deletes)"
  fi
  mkdir -p "$DB_DIR_ABS" || die "cannot create DB folder: $DB_DIR_ABS"
  setup_log
  resolve_worker
  log "siapkan: new DB $DB_FILE, team $TEAM_ID"
  run_logged "$BIN" team-register \
    --db "$DB_FILE" \
    --team-id "$TEAM_ID" \
    --market-class forex \
    --venue EXNESS \
    --instrument '*' \
    --permission run_research \
    --rules-version rules-v0.1 \
    --max-concurrent-jobs 1 \
    --actor cli:operator \
    --reason "P0B-19 demo EWMAC forward preparation"
  run_logged "$BIN" team-start \
    --db "$DB_FILE" \
    --team-id "$TEAM_ID" \
    --actor cli:operator \
    --reason "P0B-19 demo EWMAC forward preparation"
  log "siapkan selesai: $DB_FILE"
}

step_ambil() {
  if [ "$DATA_ASLI" -ne 1 ]; then
    die "ambil refuses to run without explicit --data-asli (no engine or network call was made)"
  fi
  require_db
  setup_log
  resolve_worker
  local from_utc="$FROM_UTC"
  local to_utc
  to_utc="$(python3 "$UTIL" backfill-to)" || die "cannot compute last completed H1 timestamp"
  log "ambil: real data via existing backfill job path, from=$from_utc to=$to_utc, one pair at a time"

  # Select the locked v0.4 calendar explicitly per job (P0A-26). The path is
  # relative to this repo root cwd, the same working directory the daemon
  # inherits, so the backfill gap classification matches derive-daily-bars and
  # the forward preregistration without any runtime cwd trick.
  local calendar_path="config/venue_calendar.exness_v0_4.toml"
  log "ambil: explicit backfill calendar = $calendar_path (calendar_config_path)"

  trap cleanup_ambil EXIT

  "$BIN" daemon --data-dir "$DB_DIR_ABS" --db-file "$DB_NAME" --poll-ms 200 >>"$LOG_FILE" 2>&1 &
  DAEMON_PID=$!
  sleep 0.3
  if ! kill -0 "$DAEMON_PID" 2>/dev/null; then
    log "FAILED: daemon did not stay running (another daemon on this folder?)"
    tail -n 25 "$LOG_FILE" >&2 || true
    exit 1
  fi

  local sym params key submit_out job_id status_json status job_error waited max_wait
  max_wait="${EWMAC_JOB_POLL_TIMEOUT:-3600}"
  for sym in "${PAIRS[@]}"; do
    params="$(python3 - "$sym" "$from_utc" "$to_utc" "$calendar_path" <<'PY'
import json, sys
symbol, from_utc, to_utc, calendar_path = sys.argv[1:5]
print(json.dumps({
    "provider": "exness",
    "instrument": symbol,
    "timeframe": "H1",
    "from": from_utc,
    "to": to_utc,
    "count_per_page": 1000,
    "calendar_config_path": calendar_path,
}))
PY
)"
    key="p0b19-backfill-${sym}-$(printf '%s' "$from_utc" | tr -d ':-')-$(printf '%s' "$to_utc" | tr -d ':-')"
    log "submit backfill job for $sym"
    if ! submit_out="$("$BIN" submit-job \
      --db "$DB_FILE" \
      --job-type backfill_provider_bars \
      --params-json "$params" \
      --idempotency-key "$key" \
      --timeout-seconds 1800 \
      --max-attempts 1 2>>"$LOG_FILE")"; then
      log "FAILED: submit-job for $sym"
      tail -n 25 "$LOG_FILE" >&2 || true
      exit 1
    fi
    printf '%s\n' "$submit_out" >>"$LOG_FILE"
    job_id="$(printf '%s' "$submit_out" | python3 -c 'import json,sys; print(json.load(sys.stdin)["job_id"])')" \
      || die "cannot read job_id from submit-job output for $sym"
    log "job $sym id=$job_id submitted; waiting"

    waited=0
    while :; do
      if ! status_json="$("$BIN" job-status --db "$DB_FILE" --job-id "$job_id" 2>>"$LOG_FILE")"; then
        log "FAILED: job-status for $sym ($job_id)"
        exit 1
      fi
      status="$(printf '%s' "$status_json" | python3 -c 'import json,sys; print(json.load(sys.stdin)["job"]["status"])')" \
        || die "cannot read job status for $sym"
      case "$status" in
        SUCCEEDED)
          log "job $sym $job_id SUCCEEDED"
          break
          ;;
        FAILED|CANCELLED|ABANDONED|TIMED_OUT|REJECTED)
          job_error="$(printf '%s' "$status_json" | python3 -c 'import json,sys; j=json.load(sys.stdin)["job"]; print(j.get("error_class") or "-", j.get("error_message") or "-")')" || true
          log "FAILED: job $sym $job_id status=$status error=$job_error"
          exit 1
          ;;
        *)
          ;;
      esac
      if ! kill -0 "$DAEMON_PID" 2>/dev/null; then
        log "FAILED: daemon stopped unexpectedly while waiting for $sym"
        exit 1
      fi
      if [ "$waited" -ge "$max_wait" ]; then
        log "FAILED: timeout waiting for job $sym $job_id after ${max_wait}s"
        exit 1
      fi
      sleep 2
      waited=$((waited + 2))
    done
  done
  cleanup_ambil
  log "ambil selesai: 7 pair backfill SUCCEEDED"
}

step_hitung() {
  require_db
  setup_log
  resolve_worker
  local cfg_dir="${AIGES_EWMAC_CONFIG_DIR:-$ROOT/config}"
  cfg_dir="$(abs_path "$cfg_dir")"

  if ! python3 "$UTIL" validate-config --config-dir "$cfg_dir" --repo-root "$ROOT" >>"$LOG_FILE" 2>&1; then
    log "FAILED: config validation (broken config); no engine step was run"
    tail -n 25 "$LOG_FILE" >&2 || true
    exit 1
  fi
  if ! python3 "$CHECK" --config-dir "$cfg_dir" --repo-root "$ROOT" >>"$LOG_FILE" 2>&1; then
    log "FAILED: config check against locked preregistration; no engine step was run"
    tail -n 25 "$LOG_FILE" >&2 || true
    exit 1
  fi

  local end_utc
  end_utc="$(python3 "$UTIL" end-utc \
    --calendar "$ROOT/config/venue_calendar.exness_v0_4.toml" \
    --instrument EURUSD)" || die "cannot compute --end-utc from calendar v0.4"
  log "hitung: end-utc=$end_utc (last trading day D whose 00:00 UTC decision time has been reached)"

  local precheck_out
  if ! precheck_out="$(python3 "$UTIL" check-h1 \
    --db "$DB_FILE" --end-utc "$end_utc" --pairs "${PAIRS[@]}" 2>&1)"; then
    printf '%s\n' "$precheck_out" >>"$LOG_FILE"
    printf '%s\n' "$precheck_out" >&2
    log "FAILED: H1 data is not up to end-utc=$end_utc; run ambil --data-asli again; no engine step was run"
    exit 1
  fi
  printf '%s\n' "$precheck_out" >>"$LOG_FILE"

  local sym
  for sym in "${PAIRS[@]}"; do
    run_logged "$BIN" derive-daily-bars \
      --db "$DB_FILE" \
      --provider exness \
      --instrument "$sym" \
      --day-boundary-utc 00:00 \
      --weekend-rule merge_sunday_into_monday \
      --calendar-config "$ROOT/config/venue_calendar.exness_v0_4.toml" \
      --algorithm-version derived_daily_h1_v2
    run_logged "$BIN" run-ewmac \
      --db "$DB_FILE" \
      --config "$cfg_dir/ewmac_forward_swap_full.toml" \
      --instrument "$sym" \
      --end-utc "$end_utc" \
      --team "$TEAM_ID" \
      --data-purpose forward
    run_logged "$BIN" run-ewmac \
      --db "$DB_FILE" \
      --config "$cfg_dir/ewmac_forward_swap_zero.toml" \
      --instrument "$sym" \
      --end-utc "$end_utc" \
      --team "$TEAM_ID" \
      --data-purpose forward
  done

  python3 "$UTIL" summary --db "$DB_FILE" | tee -a "$LOG_FILE"
  log "hitung selesai"
}

step_layar() {
  require_db
  setup_log
  resolve_worker
  log "layar: http://127.0.0.1:$PORT/ (Ctrl-C to stop)"
  exec "$BIN" serve-api --db "$DB_FILE" --port "$PORT" --web-dir "$ROOT/apps/client/web" >>"$LOG_FILE" 2>&1
}

step_status() {
  require_db
  setup_log
  python3 "$UTIL" summary --db "$DB_FILE" | tee -a "$LOG_FILE"
}

if [ $# -lt 1 ]; then
  usage
  exit 2
fi
STEP="$1"
shift
while [ $# -gt 0 ]; do
  case "$1" in
    --db-dir)
      [ $# -ge 2 ] || die "--db-dir needs a value"
      DB_DIR="$2"
      shift 2
      ;;
    --db-dir=*)
      DB_DIR="${1#*=}"
      shift
      ;;
    --data-asli)
      DATA_ASLI=1
      shift
      ;;
    --port)
      [ $# -ge 2 ] || die "--port needs a value"
      PORT="$2"
      shift 2
      ;;
    --port=*)
      PORT="${1#*=}"
      shift
      ;;
    --log)
      [ $# -ge 2 ] || die "--log needs a value"
      LOG_FILE="$2"
      shift 2
      ;;
    --log=*)
      LOG_FILE="${1#*=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      die "unknown argument: $1"
      ;;
  esac
done

case "$STEP" in
  siapkan|ambil|hitung|layar|status) ;;
  *)
    die "unknown step '$STEP' (expected siapkan|ambil|hitung|layar|status)"
    ;;
esac

[ -n "$DB_DIR" ] || die "--db-dir <DIR> is required"
command -v python3 >/dev/null 2>&1 || die "python3 is required"
[ -f "$UTIL" ] || die "missing helper: $UTIL"

# Refuse before creating or touching anything.
if [ "$STEP" = "ambil" ] && [ "$DATA_ASLI" -ne 1 ]; then
  die "ambil refuses to run without explicit --data-asli (no engine or network call was made)"
fi

DB_DIR_ABS="$(abs_path "$DB_DIR")"
DB_FILE="$DB_DIR_ABS/$DB_NAME"
if [ -n "$LOG_FILE" ]; then
  LOG_FILE="$(abs_path "$LOG_FILE")"
fi
check_not_forbidden_existing_db

cd "$ROOT"

case "$STEP" in
  siapkan) step_siapkan ;;
  ambil) step_ambil ;;
  hitung) step_hitung ;;
  layar) step_layar ;;
  status) step_status ;;
esac
