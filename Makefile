# Desktop installer builds. Run from the directory containing package.json.
OUT ?= dist/binaries

.PHONY: help clean clean-preview binaries macos windows linux

help:
	@printf '%s\n' \
	  'make clean-preview  List older desktop releases without removing them' \
	  'make clean          Remove older releases from the desktop dist directory' \
	  'make binaries       Build all three installers under $(OUT) (requires macOS and Docker)' \
	  'make macos          Build a native macOS app and DMG' \
	  'make windows        Cross-compile the x64 Windows installer in Docker' \
	  'make linux          Build a Debian package for the Docker builder architecture'

binaries: macos windows linux

macos:
	MAKEFLAGS= ./build.sh macos "$(OUT)/macos"

windows:
	docker buildx build --file Dockerfile.windows --output "type=local,dest=$(OUT)/windows" .

linux:
	docker buildx build --file Dockerfile.linux --output "type=local,dest=$(OUT)/linux" .

clean-preview:
	node Tools/clean-dist.mjs

clean:
	node Tools/clean-dist.mjs --apply
