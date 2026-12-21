#!/usr/bin/env bash
# A simulated NAS on your computer: the real Lanroll server with throwaway keys and storage,
# for trying the Android app on an emulator or your own phone. Works on macOS and Linux.
#
#   dev/sim-nas.sh start      build and start it (Docker if it's running, otherwise Rust)
#   dev/sim-nas.sh install    install the debug APK on the connected emulator or phone
#   dev/sim-nas.sh photos     put 6 sample photos on the emulator or phone
#   dev/sim-nas.sh pair       make a pairing code and open it in the app
#   dev/sim-nas.sh code       just print a pairing code to paste into the app
#   dev/sim-nas.sh code --new the same for a new person, whose first phone gets a recovery sheet
#   dev/sim-nas.sh status     what's on the simulated NAS
#   dev/sim-nas.sh stop       stop it (paired phones and photos are kept)
#   dev/sim-nas.sh reset      stop it and delete everything on it
#
# Settings (environment variables):
#   LANROLL_SIM_ADDR   address phones use. Default 10.0.2.2 (this computer, seen from an emulator).
#                      For a real phone use this computer's Wi-Fi address, for example 192.168.1.20.
#   LANROLL_SIM_MODE   docker or native. Default: docker if it's running.
#   LANROLL_SIM_PORT   phone port, default 8443. The admin page uses the next port.
#
# For development only: never keep real photos on it.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
sim=$root/dev/.sim
app_id=io.github.jayskarnam.lanroll.debug
apk=$root/app/android/build/outputs/apk/debug/android-debug.apk
name=lanroll-sim
[ -f "$sim/env" ] && . "$sim/env"
addr=${LANROLL_SIM_ADDR:-${saved_addr:-10.0.2.2}}
port=${LANROLL_SIM_PORT:-${saved_port:-8443}}
admin_port=$((port + 1))
mode=${LANROLL_SIM_MODE:-${saved_mode:-}}

die() { echo "sim-nas: $*" >&2; exit 1; }
say() { echo "→ $*"; }

find_adb() {
  if command -v adb >/dev/null; then echo adb; return; fi
  local sdk
  for sdk in "${ANDROID_HOME:-}" "$HOME/Library/Android/sdk" "$HOME/Android/Sdk"; do
    if [ -n "$sdk" ] && [ -x "$sdk/platform-tools/adb" ]; then echo "$sdk/platform-tools/adb"; return; fi
  done
  die "adb not found. Install Android Studio, or set ANDROID_HOME."
}

need_phone() {
  adb=$(find_adb)
  "$adb" get-state >/dev/null 2>&1 || die "no emulator or phone connected (or more than one). Check: $adb devices"
}

# The password goes through a config on stdin, so it never shows in the process list.
admin() {
  [ -f "$sim/password" ] || die "not set up yet. Run: dev/sim-nas.sh start"
  local method=$1 path=$2; shift 2
  printf 'user = "admin:%s"\n' "$(cat "$sim/password")" |
    curl -sSk --fail --noproxy '*' -K - -X "$method" "https://127.0.0.1:$admin_port$path" "$@"
}

is_up() { curl -sk --noproxy '*' -o /dev/null --max-time 2 "https://127.0.0.1:$admin_port/admin"; }

stop_nas() {
  if [ "$mode" = docker ]; then docker rm -f "$name" >/dev/null 2>&1 || true; fi
  if [ -f "$sim/pid" ]; then
    local pid; pid=$(cat "$sim/pid")
    # Only the server this script started, never another program that got the same number.
    case "$(ps -p "$pid" -o command= 2>/dev/null || true)" in *lanroll-server*) kill "$pid" ;; esac
    rm -f "$sim/pid"
  fi
}

write_config() { # $1 = store path as the server sees it, $2 = password hash, $3 = address to listen on
  cat > "$sim/lanroll.toml" <<EOF
# Made by dev/sim-nas.sh. For development only: it accepts any private address.
store = "$1"
phone_listen = "$3:$port"
admin_listen = "$3:$admin_port"
phone_address = "$addr:$port"
adapter = "generic"

[generic]
lan_subnets = ["127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]
admin_user = "admin"
admin_password_hash = "$2"
EOF
  chmod 644 "$sim/lanroll.toml"
}

start_nas() {
  case "$mode" in
    "") if command -v docker >/dev/null && docker info >/dev/null 2>&1; then mode=docker
        elif command -v cargo >/dev/null; then mode=native
        else die "needs Docker Desktop running, or Rust (macOS: brew install rust cmake)"; fi ;;
    docker|native) ;;
    *) die "LANROLL_SIM_MODE must be docker or native" ;;
  esac
  stop_nas
  if is_up; then die "port $admin_port is already in use. Set LANROLL_SIM_PORT to another port."; fi
  mkdir -p "$sim"; chmod 700 "$sim"
  printf 'saved_addr=%s\nsaved_port=%s\nsaved_mode=%s\n' "$addr" "$port" "$mode" > "$sim/env"
  [ -f "$sim/password" ] || (umask 077; LC_ALL=C tr -dc 'a-z0-9' < /dev/urandom 2>/dev/null | head -c 20 > "$sim/password" || true)

  # Reachable from this computer only, unless a real phone has to reach it.
  local bind=127.0.0.1
  [ "$addr" = 10.0.2.2 ] || bind=0.0.0.0

  say "Building the server ($mode; the first time takes a few minutes)"
  if [ "$mode" = docker ]; then
    [ -n "${LANROLL_SIM_SKIP_BUILD:-}" ] ||
      docker build -q -f "$root/server/adapters/generic/package/Dockerfile" -t "$name" "$root/server" >/dev/null
    docker volume create "$name" >/dev/null
    docker run --rm --user 0 --entrypoint chown -v "$name:/srv/lanroll" "$name" 10001:10001 /srv/lanroll
    write_config /srv/lanroll "$(docker run --rm -i "$name" hash-password < "$sim/password")" 0.0.0.0
    docker run -d --name "$name" --cap-drop ALL --security-opt no-new-privileges \
      -p "$bind:$port:$port" -p "$bind:$admin_port:$admin_port" \
      -v "$name:/srv/lanroll" -v "$sim/lanroll.toml:/config/lanroll.toml:ro" \
      "$name" start --config /config/lanroll.toml >/dev/null
  else
    (cd "$root/server" && cargo build --release --locked -q -p lanroll-server)
    local bin=$root/server/target/release/lanroll-server
    mkdir -p "$sim/store"
    write_config "$sim/store" "$("$bin" hash-password < "$sim/password")" "$bind"
    nohup "$bin" start --config "$sim/lanroll.toml" > "$sim/server.log" 2>&1 < /dev/null &
    echo $! > "$sim/pid"
  fi

  local i
  for i in $(seq 1 30); do is_up && break; sleep 1; done
  if ! is_up; then
    if [ "$mode" = docker ]; then docker logs "$name" 2>&1 | tail -20; else tail -20 "$sim/server.log"; fi
    die "the server didn't start"
  fi
  say "Simulated NAS running. Phones reach it at $addr:$port"
  say "Admin page: https://127.0.0.1:$admin_port/admin  (user admin, password in dev/.sim/password)"
  say "Your browser will warn about the certificate: the NAS makes its own."
}

# The person "Sim" on the simulated NAS, made the first time.
sim_user() {
  local id person=Sim
  [ "${1:-}" != --new ] || person="Test $(date +%s)"
  id=$(admin GET /admin/v1/users | tr '{' '\n' | grep "\"name\":\"$person\"" | grep '"removed":false' | sed -n 's/.*"id":"\([^"]*\)".*/\1/p' | head -1) || true
  [ -n "$id" ] || id=$(admin POST /admin/v1/users -H 'content-type: application/json' -d "{\"name\":\"$person\"}" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p')
  [ -n "$id" ] || die "couldn't make a person on the simulated NAS"
  echo "$id"
}

pairing_code() {
  local id; id=$(sim_user "${1:-}")
  admin POST "/admin/v1/users/$id/pairing-code" | sed -n 's/.*"qr_payload":"\(.*\)","qr_svg".*/\1/p' | sed 's/\\"/"/g'
}

install_app() {
  need_phone
  [ -f "$apk" ] || die "no APK yet. Run: cd app && ./gradlew :android:assembleDebug"
  "$adb" install -r "$apk"
}

pair() {
  need_phone
  local text; text=$(pairing_code "${1:-}")
  [ -n "$text" ] || die "no pairing code"
  "$adb" shell am start -n "$app_id/io.github.jayskarnam.lanroll.MainActivity" \
    --es lanroll.code "$(printf %s "$text" | base64 | tr -d '\n')" >/dev/null
  say "Opened in the app. Tap \"Pair this phone\" within 5 minutes."
}

photos() {
  need_phone
  local f
  for f in "$root"/dev/sample-photos/*.jpg; do "$adb" push "$f" "/sdcard/DCIM/Camera/$(basename "$f")" >/dev/null; done
  "$adb" shell content call --method scan_volume --uri content://media --arg external_primary >/dev/null
  say "Added $(ls "$root"/dev/sample-photos/*.jpg | wc -l | tr -d ' ') photos. Tap \"Back up now\" in the app."
}

status() {
  is_up || die "not running"
  say "Running ($mode), phones use $addr:$port"
  admin GET /admin/v1/audit?limit=15 | tr '{' '\n' | sed -n 's/.*"event":"\([^"]*\)".*/  \1/p'
  if [ "$mode" = native ]; then say "Files: $(find "$sim/store" -type f | wc -l | tr -d ' ') in dev/.sim/store"; fi
}

case "${1:-}" in
  start) start_nas ;;
  install) install_app ;;
  photos) photos ;;
  pair) pair "${2:-}" ;;
  code) pairing_code "${2:-}" ;;
  status) status ;;
  stop) stop_nas; say "Stopped" ;;
  reset)
    stop_nas
    if [ "$mode" = docker ]; then docker volume rm "$name" >/dev/null 2>&1 || true; fi
    rm -rf "$sim"
    say "Everything on the simulated NAS is gone. Unpair the app: long-press it → App info → Storage → Clear storage." ;;
  *) sed -n '2,25s/^# \{0,1\}//p' "$0"; exit 1 ;;
esac
