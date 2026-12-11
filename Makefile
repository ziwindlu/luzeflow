SHELL := /bin/bash
.DEFAULT_GOAL := ci

.PHONY: network-test network-install network-uninstall
PREVIEW_APP := $(CURDIR)/apps/desktop/src-tauri/target/release/bundle/macos/Luzeflow.app
NETWORK_SRC := $(CURDIR)/native/network
.PHONY: setup refs refs-update sidecar preview-app gateway-install gateway-uninstall test lint docs ci clean help

ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
THIRD_PARTY := $(ROOT)/third_party
SIDECAR_DIR := $(THIRD_PARTY)/sidecars
CLASH_META_REF := $(THIRD_PARTY)/clash-meta
CLASH_VERGE_REF := $(THIRD_PARTY)/clash-verge-rev
HUDSUCKER_REF := $(THIRD_PARTY)/hudsucker

PNPM ?= pnpm
CARGO ?= cargo
BIOME := $(ROOT)/node_modules/.bin/biome
REDOCLY := $(ROOT)/node_modules/.bin/redocly
VITEST := $(ROOT)/apps/desktop/node_modules/.bin/vitest
PREVIEW_APP := $(ROOT)/apps/desktop/src-tauri/target/release/bundle/macos/Luzeflow.app
DOCS := README.md LICENSE AGENTS.md CONTRIBUTING.md PRIVACY.md \
	docs/prd.md docs/spec.md docs/plan.md docs/design.md docs/tech-selection.md docs/roadmap.md docs/references.md \
	docs/openapi/luzeflow.yaml \
	docs/prd/README.md docs/spec/README.md \
	docs/prd/P01-first-launch.md docs/spec/P01-first-launch.md \
	docs/prd/P02-subscription.md docs/spec/P02-subscription.md \
	docs/prd/P03-nodes-mode.md docs/spec/P03-nodes-mode.md \
	docs/prd/P04-ports-overlay.md docs/spec/P04-ports-overlay.md \
	docs/prd/P05-system-proxy.md docs/spec/P05-system-proxy.md \
	docs/prd/P06-tun.md docs/spec/P06-tun.md \
	docs/prd/P07-inspect.md docs/spec/P07-inspect.md \
	docs/prd/P08-rewrite.md docs/spec/P08-rewrite.md \
	docs/prd/P09-gateway.md docs/spec/P09-gateway.md \
	docs/prd/P10-control-plane.md docs/spec/P10-control-plane.md \
	docs/prd/P11-cli.md docs/spec/P11-cli.md \
	docs/prd/P12-mcp.md docs/spec/P12-mcp.md \
	docs/prd/P13-shutdown.md docs/spec/P13-shutdown.md \
	docs/prd/P14-privacy-license.md docs/spec/P14-privacy-license.md \
	docs/prd/P15-kernel-logs.md docs/spec/P15-kernel-logs.md \
	docs/prd/P16-tailscale-exit.md docs/spec/P16-tailscale-exit.md \
	docs/prd/P17-routing-rules.md docs/spec/P17-routing-rules.md \
	docs/prd/P18-dns.md docs/spec/P18-dns.md \
	docs/prd/P19-gateway-vlan.md docs/spec/P19-gateway-vlan.md \
	docs/prd/P20-gateway-tailscale.md docs/spec/P20-gateway-tailscale.md

help:
	@printf '%s\n' \
		'make setup        - check rustc/node/pnpm and install workspace deps' \
		'make refs         - shallow-clone read-only upstream references' \
		'make refs-update  - re-fetch the reference clones' \
		'make sidecar      - download official Clash Meta darwin binaries' \
		'make preview-app  - build the local macOS .app and verify its gateway binaries' \
		'sudo make gateway-install   - install the helper and pin the preview clients' \
		'sudo make gateway-uninstall - recover and remove the installed helper' \
		'make network-install - install the preview network helper with administrator approval' \
		'make network-uninstall - restore network settings and remove the installed helper' \
		'make test         - cargo test --workspace + vitest' \
		'make lint         - rustfmt, clippy -D warnings, Biome, OpenAPI lint' \
		'make docs         - confirm required docs exist' \
		'make ci           - lint + test' \
		'make clean        - remove build artifacts (keeps third_party/)'

setup:
	@command -v rustc >/dev/null || { echo 'error: rustc is required'; exit 1; }
	@command -v cargo >/dev/null || { echo 'error: cargo is required'; exit 1; }
	@command -v node >/dev/null || { echo 'error: node is required'; exit 1; }
	@command -v $(PNPM) >/dev/null || { echo 'error: pnpm is required'; exit 1; }
	@rustc --version
	@node --version
	@$(PNPM) --version
	@if command -v rustup >/dev/null; then rustup component add rustfmt clippy; fi
	@$(PNPM) install

refs:
	@mkdir -p "$(THIRD_PARTY)"
	@if [ -d "$(CLASH_META_REF)/.git" ]; then \
		echo "reference present: $(CLASH_META_REF)"; \
	else \
		git clone --depth 1 --branch Meta https://github.com/MetaCubeX/mihomo.git "$(CLASH_META_REF)"; \
	fi
	@if [ -d "$(CLASH_VERGE_REF)/.git" ]; then \
		echo "reference present: $(CLASH_VERGE_REF)"; \
	else \
		git clone --depth 1 --branch dev https://github.com/clash-verge-rev/clash-verge-rev.git "$(CLASH_VERGE_REF)"; \
	fi
	@if [ -d "$(HUDSUCKER_REF)/.git" ]; then \
		echo "reference present: $(HUDSUCKER_REF)"; \
	else \
		git clone --depth 1 https://github.com/omjadas/hudsucker.git "$(HUDSUCKER_REF)"; \
	fi
	@echo "references are read-only. do not copy-paste Clash Verge Rev sources into this repo."

refs-update: refs
	@git -C "$(CLASH_META_REF)" fetch --depth 1 origin Meta
	@git -C "$(CLASH_META_REF)" reset --hard FETCH_HEAD
	@git -C "$(CLASH_VERGE_REF)" fetch --depth 1 origin dev
	@git -C "$(CLASH_VERGE_REF)" reset --hard FETCH_HEAD
	@git -C "$(HUDSUCKER_REF)" fetch --depth 1 origin
	@git -C "$(HUDSUCKER_REF)" reset --hard FETCH_HEAD

sidecar:
	@mkdir -p "$(SIDECAR_DIR)"
	@tag=$$(curl -fsSL -A "Mozilla/5.0" -o /dev/null -w "%{url_effective}" https://github.com/MetaCubeX/mihomo/releases/latest | sed "s|.*/||"); \
	if [ -z "$$tag" ]; then echo "error: could not resolve Clash Meta release tag"; exit 1; fi; \
	echo "downloading official Clash Meta $$tag darwin-arm64 sidecar"; \
	curl -fsSL -A "Mozilla/5.0" "https://github.com/MetaCubeX/mihomo/releases/download/$$tag/mihomo-darwin-arm64-$$tag.gz" | gunzip > "$(SIDECAR_DIR)/clash-meta-darwin-arm64"; \
	echo "downloading official Clash Meta $$tag darwin-amd64 sidecar"; \
	curl -fsSL -A "Mozilla/5.0" "https://github.com/MetaCubeX/mihomo/releases/download/$$tag/mihomo-darwin-amd64-$$tag.gz" | gunzip > "$(SIDECAR_DIR)/clash-meta-darwin-amd64"; \
	chmod +x "$(SIDECAR_DIR)/clash-meta-darwin-arm64" "$(SIDECAR_DIR)/clash-meta-darwin-amd64"; \
	echo "sidecars written under $(SIDECAR_DIR)"

preview-app:
	@set -eu; \
	test "$$(/usr/bin/id -u)" != 0 || { echo 'error: build the preview as your desktop user'; exit 1; }; \
	triple=$$(rustc -vV | sed -n 's/^host: //p'); \
	case "$$triple" in \
		aarch64-apple-darwin) arch=arm64 ;; \
		x86_64-apple-darwin) arch=amd64 ;; \
		*) echo 'error: preview-app requires macOS'; exit 1 ;; \
	esac; \
	kernel="$(SIDECAR_DIR)/clash-meta-darwin-$$arch"; \
	test -x "$$kernel" || { echo 'error: run make sidecar to obtain the official macOS kernel'; exit 1; }; \
	$(CARGO) build --locked -p luzeflowd --bin luzeflowd --bin luzeflow-helper --release --target "$$triple" --target-dir "$(ROOT)/target"; \
	binaries="$(ROOT)/apps/desktop/src-tauri/binaries"; \
	mkdir -p "$$binaries"; \
	install -m 755 "$(ROOT)/target/$$triple/release/luzeflowd" "$$binaries/luzeflowd-$$triple"; \
	/usr/bin/codesign --force --sign - --identifier dev.luzeflow.daemon "$$binaries/luzeflowd-$$triple"; \
	install -m 755 "$(ROOT)/target/$$triple/release/luzeflow-helper" "$$binaries/luzeflow-helper-$$triple"; \
	/usr/bin/codesign --force --sign - --identifier dev.luzeflow.gateway "$$binaries/luzeflow-helper-$$triple"; \
	install -m 755 "$$kernel" "$$binaries/clash-meta-$$triple"; \
	if ! /usr/bin/codesign --display "$$binaries/clash-meta-$$triple" 2>/dev/null; then \
		/usr/bin/codesign --sign - "$$binaries/clash-meta-$$triple"; \
	fi
	@$(PNPM) --filter @luzeflow/desktop tauri build --bundles app --no-sign
	@/usr/bin/codesign --force --sign - "$(PREVIEW_APP)"
	@/usr/bin/python3 -I "$(ROOT)/packaging/macos/gateway.py" verify-preview

gateway-install:
	@/usr/bin/python3 -I "$(ROOT)/packaging/macos/gateway.py" install

gateway-uninstall:
	@/usr/bin/python3 -I "$(ROOT)/packaging/macos/gateway.py" uninstall
	@/bin/bash "$(NETWORK_SRC)/package.sh" "$(PREVIEW_APP)" "$(ROOT)/target/network-package"

network-install:
	@test -f "$(PREVIEW_APP)/Contents/Resources/Luzeflow Network Helper.pkg" || { echo 'run make preview-app first'; exit 1; }
	@sudo /usr/sbin/installer -pkg "$(PREVIEW_APP)/Contents/Resources/Luzeflow Network Helper.pkg" -target /

network-uninstall:
	@if /bin/launchctl print system/dev.luzeflow.network >/dev/null 2>&1; then sudo /bin/launchctl bootout system/dev.luzeflow.network; fi
	@if [ -x /Library/PrivilegedHelperTools/dev.luzeflow.network ]; then sudo /Library/PrivilegedHelperTools/dev.luzeflow.network --recover; fi
	@sudo /bin/rm -f /Library/LaunchDaemons/dev.luzeflow.network.plist /Library/PrivilegedHelperTools/dev.luzeflow.network /Library/PrivilegedHelperTools/dev.luzeflow.network-clash-meta
	@if /usr/sbin/pkgutil --pkg-info dev.luzeflow.network.pkg >/dev/null 2>&1; then sudo /usr/sbin/pkgutil --forget dev.luzeflow.network.pkg; fi

network-test:
ifeq ($(shell uname -s),Darwin)
	@mkdir -p "$(ROOT)/target/network-tests"
	@set -eu; for unit in ProxySettings Tunnel; do \
		xcrun clang -fobjc-arc -fblocks -Wall -Wextra -Werror -I"$(NETWORK_SRC)" \
			"$(NETWORK_SRC)/$$unit.m" "$(NETWORK_SRC)/tests/$${unit}Tests.m" \
			-framework Foundation -framework SystemConfiguration -o "$(ROOT)/target/network-tests/$$unit"; \
		"$(ROOT)/target/network-tests/$$unit"; \
	done
endif

test: network-test
	@$(CARGO) test --workspace
	@$(VITEST) run --config $(ROOT)/apps/desktop/vitest.config.ts --root $(ROOT)/apps/desktop

lint:
	@$(CARGO) fmt --all -- --check
	@$(CARGO) clippy --workspace --all-targets -- -D warnings
	@$(BIOME) check apps/desktop
	@$(REDOCLY) lint docs/openapi/luzeflow.yaml

docs:
	@missing=0; \
	for f in $(DOCS); do \
		if [ ! -f "$(ROOT)/$$f" ]; then echo "missing $$f"; missing=1; fi; \
	done; \
	if [ $$missing -ne 0 ]; then exit 1; fi; \
	echo "required docs present"

ci: lint test

clean:
	@$(CARGO) clean
	@rm -rf "$(ROOT)/node_modules" "$(ROOT)/apps/desktop/node_modules" "$(ROOT)/apps/desktop/dist" "$(ROOT)/apps/desktop/src-tauri/target"
