# SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
# SPDX-License-Identifier: Apache-2.0

BANNER = U B A C

SHELL = /bin/bash -o pipefail

DIR = $(shell pwd)

# Uploads sent at once by domains-publish. The Cloudflare API accepts 1200 requests per five minutes.
PUBLISH_JOBS ?= 3

# Colors for terminal output
NO_COLOR=\033[0m
OK_COLOR=\033[32;01m
ERROR_COLOR=\033[31;01m
WARN_COLOR=\033[33;01m
INFO_COLOR=\033[36m
WHITE_COLOR=\033[1m
MAKE_COLOR=\033[33;01m%-20s\033[0m

.DEFAULT_GOAL := help

# Define common messages
# OK=[✅]
# KO=[🔴]
# WARN=[⚠️]
# INFO=[🔵]
OK=[🟢]
KO=[🔴]
WARN=[🟠]
INFO=[🔵]


.PHONY: help
help:
	@echo -e "$(OK_COLOR)      $(BANNER)$(NO_COLOR)"
	@echo "------------------------------------------------------------------"
	@echo ""
	@awk 'BEGIN {FS = ":.*##"; printf "Usage: make ${INFO_COLOR}<target>${NO_COLOR}\n"} /^[a-zA-Z_-]+:.*?##/ { printf "  ${INFO_COLOR}%-25s${NO_COLOR} %s\n", $$1, $$2 } /^##@/ { printf "\n${WHITE_COLOR}%s${NO_COLOR}\n", substr($$0, 5) } ' $(MAKEFILE_LIST)
	@echo ""

guard-%:
	@if [ "${${*}}" = "" ]; then \
		echo -e "$(ERROR_COLOR)Environment variable $* not set$(NO_COLOR)"; \
		exit 1; \
	fi

check-%:
	@if $$(hash $* 2> /dev/null); then \
		echo -e "$(OK_COLOR)$(OK)$(NO_COLOR) $*"; \
	else \
		echo -e "$(ERROR_COLOR)$(KO)$(NO_COLOR) $*"; \
	fi

##@ Development

.PHONY: check
check: ## Run cargo check
	@cargo check --all-features --all-targets

.PHONY: build
build: ## Build the project
	@cargo build

.PHONY: build-release
build-release: ## Build the project in release mode
	@cargo build --release

.PHONY: run
run: ## Run the project
	@cargo run --package ubac-web

.PHONY: watch
watch: ## Watch for changes and rebuild
	@cargo watch -x check -x test -x 'run --package ubac-web'

##@ Data

.PHONY: domains
domains: ## Write data/domains from the OpenSkiData dump (downloaded at most once a day)
	@cargo run --release --package ubac-openskidata

.PHONY: domains-catalogue
domains-catalogue: ## Write .cache/domains, the domain of every station of data/stations (not in git)
	@cargo run --release --package ubac-openskidata -- catalogue-domains

.PHONY: forecasts
forecasts: ## Write .cache/forecasts, the forecasts of every station from Open-Meteo (about two minutes, not in git)
	@cargo run --release --package ubac-forecast

.PHONY: avalanche-areas
avalanche-areas: ## Write data/avalanche-areas.json, the EAWS micro-region of each station (shapes downloaded once)
	@cargo run --release --package ubac-avalanche -- areas

.PHONY: avalanche
avalanche: ## Write .cache/forecasts/avalanche, the avalanche danger levels of the SLF and Lauegi (not in git)
	@cargo run --release --package ubac-avalanche -- ratings

.PHONY: snow-sensors
snow-sensors: ## Write data/snow-sensors.json, the sensors near each station, from the lists of the networks
	@cargo run --release --package ubac-measures -- sensors

.PHONY: snow-depths
snow-depths: ## Write .cache/forecasts/snow-depths.json, the snow measured near the stations (not in git)
	@cargo run --release --package ubac-measures

.PHONY: domains-publish
domains-publish: ## Send .cache/domains to the R2 bucket ubac-domains with the Cloudflare CLI (needs `cf auth login` or CLOUDFLARE_API_TOKEN)
	@ls .cache/domains | xargs -P $(PUBLISH_JOBS) -I{} cf r2 buckets objects upload {} \
		--bucket-name ubac-domains --file .cache/domains/{} --content-type application/json --quiet

.PHONY: stations
stations: ## Write data/stations and data/slugs.json from the OpenSkiData dump (COUNTRIES=fr,es for a few)
	@cargo run --release --package ubac-openskidata -- stations $(COUNTRIES)

##@ Assets

.PHONY: preview-image
preview-image: ## Write assets/logo/ubac-preview.png, the 1200 x 630 link preview of the pages, from the logo (needs rsvg-convert)
	@./hack/preview-image.sh

##@ Cloudflare

.PHONY: worker-dev
worker-dev: ## Run the Cloudflare Worker locally (http://localhost:8787)
	@npx --yes wrangler@4 dev

.PHONY: worker-check
worker-check: ## Build the Worker without deploying it
	@npx --yes wrangler@4 deploy --dry-run

.PHONY: deploy
deploy: ## Deploy the Worker to Cloudflare
	@npx --yes wrangler@4 deploy

##@ Testing

.PHONY: test
test: ## Run tests
	@cargo test --all-features

.PHONY: test-verbose
test-verbose: ## Run tests with verbose output
	@cargo test --all-features -- --nocapture

.PHONY: test-coverage
test-coverage: ## Run tests with coverage (requires cargo-tarpaulin)
	@cargo tarpaulin --all-features --out Html --output-dir coverage

##@ Quality

.PHONY: fmt
fmt: ## Format code
	@cargo fmt --all

.PHONY: fmt-check
fmt-check: ## Check code formatting
	@cargo fmt --all -- --check

.PHONY: clippy
clippy: ## Run clippy linter
	@cargo clippy --all-features --all-targets -- -D warnings

.PHONY: audit
audit: ## Run security audit
	@cargo audit

.PHONY: outdated
outdated: ## Check for outdated dependencies
	@cargo outdated

.PHONY: lint
lint: ## Run the prek hooks on all files
	@echo -e "$(INFO)$(INFO_COLOR)[Lint] Running prek hooks $(NO_COLOR)"
	@prek run -a

.PHONY: pre-commit
pre-commit: lint test ## Run pre-commit checks
	@echo -e "$(OK_COLOR)$(OK)$(NO_COLOR) All pre-commit checks passed"

##@ Documentation

.PHONY: doc
doc: ## Generate documentation
	@cargo doc --no-deps --all-features

.PHONY: doc-open
doc-open: ## Generate and open documentation
	@cargo doc --no-deps --all-features --open

##@ Maintenance

.PHONY: clean
clean: ## Clean build artifacts
	@echo -e "$(INFO)$(INFO_COLOR)[Clean] Processing $(NO_COLOR)"
	@cargo clean

.PHONY: update
update: ## Update dependencies
	@cargo update

.PHONY: install-tools
install-tools: ## Install development tools
	@rustup component add rustfmt clippy
	@cargo install cargo-audit cargo-outdated cargo-watch cargo-tarpaulin
