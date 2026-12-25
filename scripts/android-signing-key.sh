#!/usr/bin/env bash
# Makes one fixed Android signing key and gives it to GitHub Actions, so every
# CI build of MindCrab and DayCrab is signed the same way and installs over the
# last one. Run it once, on your own computer, where `gh` is signed in:
#
#   bash scripts/android-signing-key.sh
#
# The key stays in ~/.config/mindcrab/android-signing (keep a backup of that
# folder: losing it means uninstalling the apps once more). It never goes into
# the repo, and the password is never printed.
set -euo pipefail

REPO="${REPO:-mustafabayramguven/MindCrab}"
DIR="${MINDCRAB_SIGNING_DIR:-$HOME/.config/mindcrab/android-signing}"
KS="$DIR/release.p12"
ALIAS=mindcrab

command -v gh >/dev/null || { echo "gh is not installed (GitHub CLI)."; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "gh is not signed in: run 'gh auth login' first."; exit 1; }
command -v openssl >/dev/null || command -v keytool >/dev/null || { echo "Needs openssl or keytool."; exit 1; }

umask 077
mkdir -p "$DIR"
if [ -f "$KS" ]; then
  echo "Using the key already in $KS"
  PASS="$(cat "$DIR/password")"
else
  PASS="$(openssl rand -hex 24 2>/dev/null || head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  printf '%s' "$PASS" > "$DIR/password"
  if command -v keytool >/dev/null; then
    keytool -genkeypair -storetype PKCS12 -keystore "$KS" -storepass:file "$DIR/password" -keypass:file "$DIR/password" \
      -alias "$ALIAS" -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=MindCrab" >/dev/null 2>&1
  else
    T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
    openssl req -x509 -newkey rsa:4096 -nodes -days 10000 -subj "/CN=MindCrab" \
      -keyout "$T/key.pem" -out "$T/cert.pem" >/dev/null 2>&1
    openssl pkcs12 -export -inkey "$T/key.pem" -in "$T/cert.pem" -name "$ALIAS" \
      -passout "file:$DIR/password" -out "$KS"
  fi
  echo "Made a new key in $KS"
fi

base64 -w0 "$KS" 2>/dev/null | gh secret set ANDROID_KEYSTORE_BASE64 --repo "$REPO" \
  || base64 "$KS" | tr -d '\n' | gh secret set ANDROID_KEYSTORE_BASE64 --repo "$REPO"
printf '%s' "$PASS" | gh secret set ANDROID_KEYSTORE_PASSWORD --repo "$REPO"
printf '%s' "$PASS" | gh secret set ANDROID_KEY_PASSWORD --repo "$REPO"
printf '%s' "$ALIAS" | gh secret set ANDROID_KEY_ALIAS --repo "$REPO"

FP="$(openssl pkcs12 -in "$KS" -passin "file:$DIR/password" -nokeys 2>/dev/null \
  | openssl x509 -noout -fingerprint -sha256 2>/dev/null | cut -d= -f2 || true)"
echo "Done: GitHub has the 4 signing secrets for $REPO."
echo "Certificate SHA-256: ${FP:-unknown}"
echo "Back up $DIR somewhere safe."
