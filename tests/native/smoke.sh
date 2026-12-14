#!/usr/bin/env bash
set -euo pipefail
project="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$project"
testroot="$(mktemp -d /tmp/aftertone-native.XXXXXX)"
printf 'Native smoke test output %s\n' "$testroot"
export XDG_RUNTIME_DIR="$testroot/run"
export PIPEWIRE_RUNTIME_DIR="$XDG_RUNTIME_DIR"
export XDG_CONFIG_HOME="$testroot/config"
export XDG_DATA_HOME="$testroot/data"
export AFTERTONE_DEV_DATA="$testroot/data"
export AFTERTONE_FIXTURES=1
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d" "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d" "$XDG_DATA_HOME"
chmod 700 "$XDG_RUNTIME_DIR"
cat > "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d/90-test.conf" <<'CONF'
context.properties = { default.clock.rate = 48000 }
context.objects = [
  { factory = adapter args = {
    factory.name = support.null-audio-sink
    node.name = aftertone-test
    node.description = "Aftertone virtual test output"
    media.class = "Audio/Sink"
    audio.position = [ FL FR ]
    object.linger = true
  } }
]
CONF
cat > "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d/90-test.conf" <<'CONF'
wireplumber.profiles = { main = { monitor.alsa = disabled monitor.bluez = disabled } }
CONF
pipewire >"$testroot/pipewire.log" 2>&1 & pw=$!
wireplumber >"$testroot/wireplumber.log" 2>&1 & wp=$!
app=
xserver=
trap '[[ -z "$app" ]] || kill "$app" 2>/dev/null || true; kill "$wp" "$pw" 2>/dev/null || true; [[ -z "$xserver" ]] || kill "$xserver" 2>/dev/null || true' EXIT
export DISPLAY=${AFTERTONE_TEST_DISPLAY:-:84} GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1
unset WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE
export XDG_CURRENT_DESKTOP=GNOME
Xvfb "$DISPLAY" -screen 0 1500x1024x24 -nolisten tcp -noreset >"$testroot/x11.log" 2>&1 & xserver=$!
sleep 1
wpctl status > "$testroot/audio-devices.txt"
./src-tauri/target/debug/aftertone >"$testroot/desktop.log" 2>&1 & app=$!
point() { python3 tests/native/x11_input.py "$@"; }
capture() { import -window root -crop "$1+0+0" "$2"; }
for attempt in {1..16}; do if point w,0.1 2>/dev/null; then break; fi; sleep .5; done
sleep 1.2
mkdir -p "$testroot/screenshots"
capture 1320x850 "$testroot"/screenshots/onboarding.png
point c,451,591 w,0.6
capture 1320x850 "$testroot"/screenshots/empty-library.png
point c,75,730 w,0.5
capture 1320x850 "$testroot/settings.png"
echo "$testroot"
point c,836,174 w,0.35 c,368,489 w,5.0 c,76,103 w,0.7
capture 1320x850 "$testroot"/screenshots/library.png
point c,70,277 w,0.4
capture 1320x850 "$testroot/songs.png"
point c,278,369 w,2.6
wpctl status > "$testroot/playback-devices.txt"
snapshot() {
  python3 - "$testroot/data/library.sqlite3" "$1" <<'PYSQL'
import json,sqlite3,sys
db=sqlite3.connect(sys.argv[1])
row=db.execute("SELECT state FROM playback_sessions").fetchone()
step=sys.argv[2]
state=json.loads(row[0])
print(step, state["phase"], f'{state["position"]:.2f}s', state["output"], flush=True)
if step=="native-play":
    assert state["phase"]=="playing_local" and state["position"]>0
elif step in ("native-pause","native-seek"):
    assert state["phase"]=="paused"
    if step=="native-seek": assert 7 < state["position"] < 12
elif step=="transition-early":
    assert state["phase"] in ("playing_stream","switching_source")
elif step=="transition-late":
    assert state["phase"]=="playing_local" and state["position"]>4
    assert db.execute("SELECT state FROM transfers ORDER BY id DESC LIMIT 1").fetchone()[0]=="verified"
    assert state["output"]["resampling"]
PYSQL
}
snapshot native-play
point c,40,806 w,0.4
capture 1320x850 "$testroot"/screenshots/now-playing.png
point c,659,797 w,2.1
snapshot native-pause
point c,772,553 w,2.7
if ! snapshot native-seek 2>"$testroot/seek-pointer-check.log"; then
  capture 1320x850 "$testroot/seek-pointer.png"
  point c,775,751 k,Right w,2.7
  snapshot native-seek
fi
timeout --signal INT --kill-after 2s 14s pw-record --target aftertone-test -P '{ stream.capture.sink = true }' --rate 48000 --channels 2 "$testroot/transition-capture.wav" >"$testroot/record.log" 2>&1 & recorder=$!
point c,79,729 w,0.4 c,837,174 w,0.4 c,570,490 w,3.0
snapshot transition-early
transition_ready=false
for _ in {1..12}; do
  if snapshot transition-late > "$testroot/transition-state.txt" 2>&1; then
    transition_ready=true
    break
  fi
  sleep 1
done
cat "$testroot/transition-state.txt"
"$transition_ready"
wpctl status > "$testroot/transition-devices.txt"
pw-link -l > "$testroot/links.txt"
point c,42,807 w,0.5
capture 1320x850 "$testroot/transition.png"
point r,820,660 w,0.6
capture 820x660 "$testroot"/screenshots/compact-player.png
wait "$recorder" || true
python3 - "$testroot/data/library.sqlite3" "$testroot" <<'PYSQL'
import json,pathlib,sqlite3,sys
db=sqlite3.connect(sys.argv[1])
testroot=pathlib.Path(sys.argv[2])
watched=testroot/"completed"
watched.mkdir()
settings=json.loads(db.execute("SELECT value FROM application_settings").fetchone()[0])
settings["watch_folder"]=str(watched)
db.execute("UPDATE application_settings SET value=?",(json.dumps(settings),))
db.commit()
source=pathlib.Path("fixtures/audio")
(watched/"complete.flac").write_bytes((source/"pale-current.flac").read_bytes())
(watched/"partial.flac").write_bytes((source/"interrupted.part").read_bytes())
inbox=testroot/"data"/"companion-v1"
message=json.dumps({"version":1,"kind":"completed","path":str(watched/"complete.flac")})
for number in range(2): (inbox/f"test-{number}.json").write_text(message)
PYSQL
sleep 11
python3 - "$testroot/data/library.sqlite3" <<'PYSQL'
import sqlite3,sys
db=sqlite3.connect(sys.argv[1])
assert db.execute("SELECT COUNT(*) FROM audio_files WHERE origin='nicotine'").fetchone()[0]==1
assert db.execute("SELECT COUNT(*) FROM transfers WHERE state='recognized'").fetchone()[0]==1
print("Stable completed-file recognition and duplicate suppression passed.")
PYSQL
echo "Native visual and playback results: $testroot"
