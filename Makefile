RUFFLE_REV := cac5c99ce4a17e606f4ee3090389bb878f852055
CARGO ?= cargo
JOBS ?= $(shell nproc)
ROUX ?= $(abspath ../roux)
OUTPUT := $(ROUX)/workspace/output
CROSS := $(OUTPUT)/aarch64/toolchain/bin/aarch64-roux-linux-gnu-
RUST_BIN := $(OUTPUT)/host/usr/lib/rust/bin
TRIPLE := aarch64-unknown-linux-gnu
CPU ?= cortex-a53
ART := $(CURDIR)/target

.PHONY: all handheld package source upstream check
all: upstream
	$(CARGO) build --release --locked --jobs $(JOBS) --target-dir "$(ART)"
	install -Dm755 "$(ART)/release/libfeather_libretro.so" build/feather_libretro.so

upstream: vendor/ruffle/Cargo.toml
	@test "$$(git -C vendor/ruffle rev-parse HEAD)" = "$(RUFFLE_REV)" || { echo "Feather requires Ruffle $(RUFFLE_REV)"; exit 1; }
	@set -e; for patch in "$(CURDIR)"/patches/*.patch; do \
		if ! git -C vendor/ruffle apply --reverse --check "$$patch" 2>/dev/null; then \
			git -C vendor/ruffle apply "$$patch" || { \
				echo "$${patch##*/} does not fit vendor/ruffle. Move that folder away and run make again."; exit 1; \
			}; \
		fi; \
	done

vendor/ruffle/Cargo.toml:
	mkdir -p vendor
	git clone --depth 1 --branch v0.6.0 https://github.com/ruffle-rs/ruffle.git vendor/ruffle

handheld: upstream
	PATH="$(RUST_BIN):$$PATH" CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$(CROSS)gcc" \
	CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C target-cpu=$(CPU) -C link-arg=-Wl,-z,pack-relative-relocs" \
	CC_aarch64_unknown_linux_gnu="$(CROSS)gcc" AR_aarch64_unknown_linux_gnu="$(CROSS)ar" \
	$(CARGO) build --release --locked --jobs $(JOBS) --features handheld --target $(TRIPLE) --target-dir "$(ART)"
	install -Dm755 "$(ART)/$(TRIPLE)/release/libfeather_libretro.so" build/handheld/feather_libretro.so

package: handheld
	install -Dm755 build/handheld/feather_libretro.so build/handheld/package/core/feather_libretro.so
	install -Dm644 "muos/Adobe Flash.json" "build/handheld/package/manifest/core/Game Engine/Adobe Flash.json"
	rm -f build/handheld/Feather.muxzip
	cd build/handheld/package && zip -q ../Feather.muxzip core/feather_libretro.so "manifest/core/Game Engine/Adobe Flash.json"

source: all
	CARGO="$(CARGO)" python3 tools/source.py

check: all
	python3 tests/smoke.py build/feather_libretro.so
