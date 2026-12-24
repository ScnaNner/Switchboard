APP := build/Switchboard.app
SRC := macos-app/Sources
export MACOSX_DEPLOYMENT_TARGET=14.0
.PHONY: build bindings run test
build: bindings build/Switchboard.icns
	cd macos-app && swift build -c release
	mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources
	cp build/Switchboard.icns $(APP)/Contents/Resources/
	cp macos-app/.build/release/Switchboard $(APP)/Contents/MacOS/
	cp macos-app/Info.plist $(APP)/Contents/
	codesign --force --sign - $(APP)
bindings:
	cd rust-core && cargo build --release --lib && cargo build --features cli --bin uniffi-bindgen
	mkdir -p build/generated $(SRC)/CoreFFI
	cd rust-core && target/debug/uniffi-bindgen generate --library target/release/librust_core.a --language swift --out-dir ../build/generated
	cp build/generated/rust_core.swift $(SRC)/Switchboard/
	cp build/generated/rust_coreFFI.h $(SRC)/CoreFFI/
	cp build/generated/rust_coreFFI.modulemap $(SRC)/CoreFFI/module.modulemap
run: build
	open $(APP)
test:
	cd rust-core && cargo test

smoke: build
	bash scripts/smoke.sh

swift-test: bindings
	cd macos-app && swift test -c release

build/Switchboard.icns: scripts/Icon.swift $(SRC)/Switchboard/Mark.swift
	mkdir -p build/Switchboard.iconset
	xcrun swiftc -parse-as-library $^ -o build/icon-renderer
	build/icon-renderer
	iconutil -c icns build/Switchboard.iconset -o $@

previews: bindings
	cd macos-app && SWITCHBOARD_PREVIEWS="$(CURDIR)/build/previews" swift test -c release --filter AppearanceTests
