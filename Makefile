PYTHON ?= python3

.PHONY: release-lint site-figures site-render site-lint setup native native-test test lint studio desktop desktop-toolbar-test engine-package reports verify
setup:
	uv sync --locked
	uv run --locked python scripts/engine_lts.py

.PHONY: ui-format-lint ui-web-lint ui-lint ui-coverage-lint
ui-coverage-lint:
	$(PYTHON) scripts/ui_gate.py inventory

ui-format-lint:
	npm ci --prefix desktop --no-audit --no-fund
	desktop/node_modules/.bin/prettier --check 'src/evoninfer/static/*.{css,html,js}' scripts/ui_probe.js scripts/work_probe.js

ui-web-lint: ui-coverage-lint
	mkdir -p .build
	rm -f .build/ui-passed.json .build/ui-tests.xml
	uv run --locked pytest -q tests/test_console_layout.py tests/test_setup_browser.py tests/test_ui_audit.py tests/test_ui_gate.py tests/test_work_ui.py tests/test_work_memory.py --junitxml=.build/ui-tests.xml

ui-lint: ui-format-lint ui-web-lint
ifeq ($(shell uname -s),Darwin)
ui-lint: desktop-toolbar-test
	$(PYTHON) scripts/ui_gate.py stamp
endif

# Release signing needs every test, including those outside ui-web-lint.
.PHONY: client-acceptance client-headless client-desktop
client-acceptance client-headless client-desktop:
	@test "$$(uname -s)" = Darwin
	mkdir -p .build
	uv run --locked python scripts/ui_gate.py $(if $(filter client-acceptance,$@),full,$(patsubst client-%,%,$@))

native:
	$(PYTHON) scripts/engine_lts.py

native-test: native work-ttft-lint
	uv run --locked pytest -q tests/test_lts*.py tests/test_engine_restart.py

.PHONY: work-ttft-lint
work-ttft-lint:
	$(PYTHON) scripts/check_work_ttft.py

test:
	uv run --locked pytest -m 'not browser'
	uv run --locked evoninfer selftest

# Keep client acceptance and archived evidence independent of engine builds.
.PHONY: perf-lint perf-journal-lint perf-32k-lint perf-work-history-lint
perf-lint: perf-journal-lint performance-report
	uv run --locked pytest -q tests/test_agent_32k.py tests/test_ci_performance_report.py tests/test_live_ci.py tests/test_performance_lint.py tests/test_workload_lint.py

perf-32k-lint:
	uv run --locked pytest -q tests/test_agent_32k.py tests/test_ci_performance_report.py

perf-work-history-lint:
	uv run --locked python scripts/check_work_live.py docs/performance/experiments/mac16-work-live/attempts/20261219T023153Z-b909aebe

.PHONY: perf-tool-accuracy-lint
perf-tool-accuracy-lint:
	uv run --locked python scripts/check_tool_accuracy.py "$(TOOL_ATTEMPT)"

.PHONY: iteration-lint
iteration-lint:
	node --test scripts/iterations.test.mjs
	node scripts/iterations.mjs

perf-journal-lint:
	$(PYTHON) scripts/perf_journal.py check

site-figures:
	uv run --no-project --python 3.12 --with matplotlib==3.10.8 python scripts/render_site_figures.py

site-render:
	uv run --locked python scripts/site_evidence.py --write

.PHONY: performance-report
performance-report:
	uv run --locked python scripts/ci_performance_report.py

release-lint: iteration-lint work-ttft-lint performance-report ui-coverage-lint site-lint
	uv run --locked python scripts/release_surfaces.py

site-lint:
	uv run --locked python scripts/export_mac_matrix.py
	uv run --locked python scripts/site_evidence.py
	uv run --locked pytest -q tests/test_site_evidence.py tests/test_site_editorial.py tests/test_update_highlights.py tests/test_website.py tests/test_perf_journal.py -m 'not browser'

.PHONY: structured-lint
structured-lint:
	uv run --locked pytest -q tests/test_structured.py tests/test_lts.py tests/test_lts_admission.py tests/test_engine_restart.py tests/test_api.py

lint: iteration-lint work-ttft-lint ui-coverage-lint site-lint structured-lint
	uv run --locked ruff check
	uv run --locked ruff format --diff
	cargo fmt --check --manifest-path desktop/src-tauri/Cargo.toml

studio:
	uv run --locked --extra bot evoninfer console

desktop:
	uv run --locked --group desktop python scripts/build_desktop.py

# Tauri validates both of these bundled resources even for cargo test.
.PHONY: desktop-rust-test
desktop-rust-test: native
	uv run --locked --group desktop python scripts/build_desktop.py --host-only
	uv run --locked --group desktop python scripts/bundle_setup_engine.py .build/desktop .build/desktop
	uv run --locked --group desktop python scripts/desktop_licenses.py
	cargo test --locked -j1 --manifest-path desktop/src-tauri/Cargo.toml

desktop-toolbar-test:
	mkdir -p .build
	xcrun swiftc -typecheck scripts/work_entry.swift
	xcrun clang -fobjc-arc -mmacosx-version-min=13.0 -framework AppKit -framework WebKit desktop/src-tauri/src/workspace_toolbar.m desktop/tests/workspace_toolbar.m -o .build/toolbar-test
	.build/toolbar-test
	xcrun clang -fobjc-arc -mmacosx-version-min=13.0 -framework AppKit -framework WebKit -framework UserNotifications desktop/tests/server_menu.m -o .build/server-menu-test
	.build/server-menu-test
	xcrun clang -fobjc-arc -mmacosx-version-min=15.0 -framework AppKit desktop/tests/update_highlights.m -o .build/update-highlights-test
	.build/update-highlights-test

engine-package: native
	$(PYTHON) scripts/package_engine.py

reports:
	uv run --script scripts/render_reports.py

verify:
	uv run --locked python scripts/check_release.py

.PHONY: rust-core-test rust-work-test rust-work-dev
RUST_CORE := desktop/core
RUST_HOST := $(RUST_CORE)/target/release/evoninfer-client-host

rust-core-test:
	cd $(RUST_CORE) && cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings
	cd $(RUST_CORE) && cargo test --locked

rust-work-test: rust-core-test
	test -x "$(EVONINFER_BOT_RUNTIME)"
	cd $(RUST_CORE) && EVONINFER_BOT_RUNTIME="$(abspath $(EVONINFER_BOT_RUNTIME))" cargo test --locked --test console -- --ignored

# Use an existing developer app for the native window and unmodified plugin bundle.
# Always stage in a fresh directory. This target does not produce a distributable.
rust-work-dev:
	test "$$(uname -s)" = Darwin && test -x "$(DEV_APP)/Contents/Resources/harness/evonbot"
	cd $(RUST_CORE) && cargo build --release --locked
	mkdir -p .build/rust-work
	@set -eu; out="$$(mktemp -d .build/rust-work/dev.XXXXXX)/EvonWork.app"; \
	contents="$$out/Contents"; resources="$$contents/Resources"; \
	mkdir -p "$$resources/local-engine"; \
	for item in MacOS Info.plist Frameworks; do \
		if [ -e "$(DEV_APP)/Contents/$$item" ]; then /usr/bin/ditto "$(DEV_APP)/Contents/$$item" "$$contents/$$item"; fi; \
	done; \
	for item in icon.icns licenses harness local-engine/libexec; do \
		/usr/bin/ditto "$(DEV_APP)/Contents/Resources/$$item" "$$resources/$$item"; \
	done; \
	/usr/bin/install -m 755 "$(RUST_HOST)" "$$resources/evoninfer-client-host"; \
	for name in evoninfer nanoagent; do ln -s ../evoninfer-client-host "$$resources/local-engine/$$name"; done; \
	/usr/bin/codesign --force --sign - --timestamp=none "$$out"; \
	/usr/bin/codesign --verify --deep --strict "$$out"; \
	test -z "$$(find "$$resources" \( -iname '*.py' -o -iname '*.pyc' -o -iname 'python3*' -o -iname 'libpython*' -o -name client-runtime \) -print -quit)"; \
	env -i HOME="$$PWD/.build/rust-work" PATH='' "$$resources/local-engine/evoninfer" selftest; \
	echo "$$out"

.PHONY: rust-work-webkit
rust-work-webkit:
	test -x "$(RUST_APP)/Contents/Resources/evoninfer-client-host"
	PLAYWRIGHT_CORE="$(PLAYWRIGHT_CORE)" node desktop/core/tests/webkit.mjs "$(RUST_APP)"
	cd $(RUST_CORE) && PLAYWRIGHT_CORE="$(PLAYWRIGHT_CORE)" cargo test --locked --bin evoninfer-client-host desktop_background_switch_in_webkit -- --ignored --nocapture --test-threads=1
