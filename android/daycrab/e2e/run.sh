#!/usr/bin/env bash
# Emulator check for DayCrab: connects to a local MindCrab server with seeded data,
# screenshots every screen and widget, ticks tasks from the widgets and checks the
# vault on the server changed. Runs inside reactivecircus/android-emulator-runner.
set -uo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${E2E_OUT:-$PWD/e2e-out}"
VAULT="${E2E_VAULT:?}"
APK="${E2E_APK:?}"
mkdir -p "$OUT"
fails=0
step() { echo "::group::$*"; }
end() { echo "::endgroup::"; }
shot() { sleep "${2:-1.5}"; adb exec-out screencap -p > "$OUT/$1.png"; echo "shot $1"; }
ui() { python3 "$HERE/ui.py" "$@" || { echo "::warning::ui $* failed"; fails=$((fails+1)); }; }
check() { local what="$1"; shift; if "$@"; then echo "OK: $what"; else echo "::error::FAILED: $what"; fails=$((fails+1)); fi; }
no_crash() { ! grep -q 'FATAL EXCEPTION' "$OUT/logcat.txt"; }

step install
adb shell settings put global window_animation_scale 1
adb install -r -g "$APK"
adb shell appwidget grantbind --package app.daycrab --user 0 || true
# Let the launcher settle after boot, so its not-responding dialog doesn't cover the app.
sleep 20
adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS >/dev/null || true
adb logcat -c
end

step setup
# The app takes plain http only from the device itself.
adb reverse tcp:3436 tcp:3436
adb shell am start -W -n app.daycrab/.e2e.E2eSetupActivity --es url http://127.0.0.1:3436 --es token e2e-token-0123456789
ok=0
for i in $(seq 1 40); do
  if adb logcat -d -s DayCrabE2E | grep -q "E2E setup ok"; then ok=1; break; fi
  if adb logcat -d -s DayCrabE2E | grep -q "E2E setup failed"; then break; fi
  sleep 1
done
adb logcat -d -s DayCrabE2E | tail -5
check "connects and syncs" [ "$ok" = 1 ]
end

step app
adb shell am start -W -n app.daycrab/.ui.MainActivity
shot 01-celebration 3
ui tap Devam
shot 02-today 2
ui tap "Spor salonu"
shot 03-today-after-tap 1.5
ui taplast "Takvim"
shot 04-calendar 2
ui taplast "Alışkanlık"
shot 05-habits 2
ui taplast "İstatistik"
shot 06-stats 2
ui taplast "Ayarlar"
shot 07-settings 1.5
ui taplast "Bugün"
ui tap "Yeni görev"
# Type only once the field has focus, and check the text is there before Enter.
ui type "saat 10 ders calis #okul"
shot 08-quickadd 1.5
adb shell input keyevent 66
shot 09-after-add 2
end

step widgets
adb shell input keyevent 3
adb shell am start -W -n app.daycrab/.e2e.WidgetHostActivity
shot 10-widgets 8
# The task added a moment ago sits at the top of the widget, fully in view.
ui tap "ders calis"
shot 11-widget-flash 0.3
shot 12-widget-after 2.5
ui tap "+1"
shot 13-habit-plus 1.5
adb shell input swipe 500 1500 500 400
shot 14-widgets-scrolled 1.5
end

step bigtask
# Start clean so the other widgets' sessions from the step before don't hold the big one up.
adb shell input keyevent 3
sleep 3
adb shell am start -W -n app.daycrab/.e2e.WidgetHostActivity --es only big --es pick Tez
shot 15-bigtask 10
ui tap "Bulgular"
shot 16-bigtask-tick 5
end

step logs
adb logcat -d | grep -E "DayCrab|Glance|AppWidget|FATAL|E AndroidRuntime" | grep -v "	at " | tail -150
end

step server
sleep 8   # flush runs 3 s after a change
grep -rn "Su faturası\|Bulgular\|ders calis" "$VAULT" || true
check "app tick reached the server" grep -q -- '- \[x\] 18:00 - 19:30 Spor salonu' "$VAULT/Journal/$(date +%F).md"
check "widget tick reached the server" grep -rq -- '- \[x\] .*ders calis' "$VAULT/Journal"
check "big task subtask tick reached the server" grep -q -- '- \[x\] Bulgular' "$VAULT/Projects/Tez.md"
check "quick add reached the server" grep -rq 'ders calis' "$VAULT/Journal"
check "habit +1 reached the server" grep -q "log $(date +%F) su +1" "$VAULT/DayCrab/Habits.md"
end

step mindcrab
# The notebook app's release APK starts and reaches the Rust core and the keystore.
adb install -r -g "$(ls "${E2E_MAIN_APK_DIR:?}"/*.apk | head -1)"
adb shell am start -W -n app.mindcrab/.ui.MainActivity
shot 17-mindcrab 6
check "mindcrab runs" test -n "$(adb shell pidof app.mindcrab)"
end

step token
# Last: root restarts adbd. The token must be on the phone only encrypted.
adb root >/dev/null; sleep 3; adb wait-for-device
conf="$(adb shell cat /data/data/app.daycrab/files/daycrab/config.json)"
check "token is sealed" grep -q '"sealed"' <<<"$conf"
check "token is not in the clear" bash -c '! grep -q e2e-token <<<"$1"' _ "$conf"
end

adb logcat -d | grep -E "DayCrab|AndroidRuntime|FATAL" | tail -200 > "$OUT/logcat.txt" || true
check "no crash" no_crash
# Small copies of the screenshots in the log, so they can be read without the artifact.
python3 -m pip install -q pillow >/dev/null 2>&1 || true
python3 - "$OUT" <<'PY' || true
import base64, io, pathlib, sys
from PIL import Image
for f in sorted(pathlib.Path(sys.argv[1]).glob("*.png")):
    im = Image.open(f).convert("RGB")
    im.thumbnail((360, 800))
    b = io.BytesIO()
    im.save(b, "JPEG", quality=55)
    print("SHOT-B64", f.name, base64.b64encode(b.getvalue()).decode())
PY
echo "e2e failures: $fails"
exit $fails
