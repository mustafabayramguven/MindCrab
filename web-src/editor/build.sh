#!/bin/sh
# Rebuilds apps/docscrab/web/vendor/cm.js from the pinned packages in package-lock.json.
set -e
cd "$(dirname "$0")"
npm ci --no-audit --no-fund
npx esbuild index.js --bundle --format=esm --minify --legal-comments=none --target=es2020 --outfile=../../apps/docscrab/web/vendor/cm.js
