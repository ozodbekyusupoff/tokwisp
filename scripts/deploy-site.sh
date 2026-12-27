#!/bin/sh
# Builds the website and puts it on Firebase Hosting (https://tokwisp.web.app).
#   scripts/deploy-site.sh            deploy
#   scripts/deploy-site.sh --dry-run  build and check only; SKIP_BUILD=1 deploys what is in dist
# The project comes from .firebaserc, or from FIREBASE_PROJECT. Sign in once with "npx firebase-tools login", or set GOOGLE_APPLICATION_CREDENTIALS to a service account file.
set -eu
cd "$(dirname "$0")/.."
[ -n "${SKIP_BUILD:-}" ] || (cd apps/website && npm ci --no-audit --no-fund && npm run wasm && npm run build)
[ -f apps/website/dist/index.html ] || { echo "the build has no index.html" >&2; exit 1; }
# Firebase's free plan refuses programs, and they belong in the GitHub release anyway.
if find apps/website/dist -type f \( -name '*.exe' -o -name '*.zip' -o -name '*.tar.gz' -o -name '*.vsix' \) | grep .; then
  echo "these files must not be on the site" >&2
  exit 1
fi
[ "${1:-}" != --dry-run ] || { echo "built, not deployed"; exit 0; }
npx -y firebase-tools@16.0.1 deploy --only hosting --non-interactive ${FIREBASE_PROJECT:+--project "$FIREBASE_PROJECT"}
