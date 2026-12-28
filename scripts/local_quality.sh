#!/usr/bin/env bash
# Run the portable quality jobs sequentially in a disposable checkout.
# Run once per OS with the reviewed base commit as the only argument.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
base=$(git rev-parse --verify "${1:?Pass the base revision}^{commit}")
test -z "$(git status --porcelain)" || { echo 'Use a clean checkout.' >&2; exit 1; }
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2 RUST_TEST_THREADS=2
export UV_CONCURRENT_BUILDS=1 UV_CONCURRENT_INSTALLS=2 OMP_NUM_THREADS=1
make performance-report
if [ "$(uname -s)" = Darwin ]; then
  uv run --locked python scripts/live_ci.py --local "$HOME/.local/share/evonwork-live-ci"
fi
for v in 3.11 3.12; do
  export UV_PYTHON="$v" UV_PROJECT_ENVIRONMENT="$PWD/.build/local-$v"
  uv sync --locked
  uv run --locked python --version
  cargo build --locked --release --manifest-path native/fusion/Cargo.toml --target-dir .build/fusion
  cargo test --locked --manifest-path native/fusion/Cargo.toml --target-dir .build/fusion
  make lint test verify
  if [ "$(uname)" = Darwin ] && [ "$v" = 3.11 ]; then make desktop-toolbar-test; fi
  echo "contracts $v OK"
done
if [ "$(uname)" = Linux ]; then
  uv run playwright install chromium webkit
  EVON_VISUAL_EVIDENCE=.build/ui-evidence make ui-web-lint
  uv run pytest -m browser --ignore=tests/test_console_layout.py
  npm ci --prefix desktop --no-audit --no-fund
  desktop/node_modules/.bin/prettier --check 'src/evoninfer/static/*.{css,html,js}'
fi
uv run --locked python scripts/perf_journal.py check --base "$base"
make perf-journal-lint site-render release-lint
git diff --exit-code --stat -- CHANGELOG.md website/public
echo "All checks passed on $(uname -s)"
