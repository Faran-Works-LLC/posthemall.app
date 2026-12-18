# Desktop installer builds. Run from the directory containing package.json.
OUT ?= dist/binaries

.PHONY: help binaries macos windows linux

help:
	@printf '%s\n' \
	  'make binaries    Build all three installers under $(OUT) (requires macOS and Docker)' \
	  'make macos       Build a native macOS app and DMG' \
	  'make windows     Cross-compile the x64 Windows installer in Docker' \
	  'make linux       Build a Debian package for the Docker builder architecture'

binaries: macos windows linux

macos:
	MAKEFLAGS= ./build.sh macos "$(OUT)/macos"

windows:
	docker buildx build --file Dockerfile.windows --output "type=local,dest=$(OUT)/windows" .

linux:
	docker buildx build --file Dockerfile.linux --output "type=local,dest=$(OUT)/linux" .
