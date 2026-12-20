# Post Them all

Post Them all is a Tauri 2 desktop app for macOS, Windows and Linux. Choose a brand, write a post, and publish immediately to any combination of its X, Facebook, Instagram and LinkedIn accounts. The app keeps a separate publishing history for each brand and connects directly to the social platforms. You can build and run it locally without a server, AWS account or social media credentials.

[Download Post Them all](https://postthemall.app/#downloads) · [Code signing policy](https://postthemall.app/policies.html#code-signing) · [Privacy policy](https://postthemall.app/policies.html#privacy)

## Code signing policy

The current Windows installer is unsigned. Faran Works LLC is preparing an application to SignPath Foundation. No Foundation approval or signature is implied. The proposed credit, if accepted, is “Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)”.

- [@farannegarestan](https://github.com/farannegarestan) is the author with commit access, reviewer for outside contributions and manual signing approver. Outside changes, including changes to builds and workflows, require maintainer review before merging.
- All project members must use MFA on GitHub and SignPath. The approver must verify the source revision, workflow, product, version and artifact for each signing request. We investigate reports of misuse with the Foundation. Contact [support@faran.works](mailto:support@faran.works).
- Only project-owned Windows binaries built from reviewed source by GitHub-hosted runners are eligible for a request. Never submit third-party libraries, Microsoft WebView2 components or a local build for Foundation signing.

For a verifiable unsigned test build, run the [desktop workflow](https://github.com/Faran-Works-LLC/posthemall.app/actions/workflows/desktop.yml) with **Build only the unsigned Windows x64 NSIS installer** selected. It checks the installer and embedded app metadata, bundled licenses and native launch before uploading the installer as a workflow artifact. The workflow has no signing credentials and does not publish a release.

### Install and remove on Windows

Download the x64 setup executable from the official site, compare its SHA-256 with the linked manifest and run the installer. Setup installs the app and uninstaller, can create shortcuts and may download the Microsoft WebView2 Runtime if needed. To remove the app, quit it and select **Settings → Apps → Installed apps → Post Them all → Uninstall**. Disconnect channels and delete unwanted local history first if you also want to clear stored credentials and posts. Uninstalling does not retract online posts.

## Run from source

Run the commands below from the directory containing `package.json` and `src-tauri/`. This repository includes the desktop source, [icons and logo](graphics/), [third-party notices](Resources/TextParser-Licenses.txt) and build scripts. A fresh clone needs no files from a parent directory.

Install Node.js 24 with npm, [stable Rust with Cargo](https://rustup.rs/) and the [Tauri 2 prerequisites for your OS](https://v2.tauri.app/start/prerequisites/). The project includes its own Tauri CLI through npm.

| Platform          | Native prerequisites                                                                                                                                                                |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| macOS 13 or later | Xcode Command Line Tools. Run `xcode-select --install` if needed.                                                                                                                   |
| Windows           | Microsoft C++ Build Tools with the Desktop development with C++ workload, Windows SDK, WebView2 Runtime and the MSVC Rust toolchain.                                                |
| Linux             | WebKitGTK 4.1, a C/C++ toolchain, OpenSSL, AppIndicator, librsvg and D-Bus development libraries. Use an unlocked Secret Service provider such as GNOME Keyring for saved accounts. |

For Debian or Ubuntu, the following command installs the desktop build dependencies.

```sh
sudo apt-get update
sudo apt-get install -y build-essential pkg-config curl wget file libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev libdbus-1-dev patchelf
```

From the repository root, run these commands in a terminal.

```sh
npm ci
npm run desktop
```

The first launch compiles Rust dependencies and opens the desktop window. Leave the terminal running during development. Tauri starts Vite on `127.0.0.1:1420` automatically. Running `npm run dev` alone starts only the web frontend.

## Publish your first post

1. Open **Manage brands** and rename the starter brand or add one.
2. Choose the brand, open **Manage channels**, and enter the credentials for the platforms you want to use. See [account requirements](#account-requirements) below. Verify the displayed account before confirming it.
3. Write the post and select the destination accounts. Instagram requires a publicly accessible HTTPS JPEG. Review the selected brand and channels before choosing **Publish now**. This sends a real post immediately.
4. Open **Post history** to check each result. If delivery is uncertain, check the destination account before retrying.

The app stores credentials in the operating system’s credential store. Local post history and photos are unencrypted. Development and release builds share the app identifier `app.socialpost.desktop`. Use test accounts for development and close any other running copy.

## Account requirements

Only connect the platforms you plan to use. Enter credentials in **Manage channels** and keep them out of the source tree.

| Channel   | What to provide                                                                                                                                                                                                             |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| X         | An OAuth 2.0 user token or a public client ID for browser sign-in. Register `http://127.0.0.1:48761/callback` for the browser flow. To renew a pasted token, supply the matching client ID and refresh token.               |
| Facebook  | A Page access token with permission to read the Page and manage its posts.                                                                                                                                                  |
| Instagram | An Instagram Login token for a Business or Creator account with publishing access.                                                                                                                                          |
| LinkedIn  | For a personal profile, use a member token with publishing access or native browser sign-in. For a company Page, supply the organization ID and an administrator token with organization lookup and publishing permissions. |

## Build an installer

After `npm ci`, run the command for your host OS from the repository root.

| Host    | Command                                          | Output                      |
| ------- | ------------------------------------------------ | --------------------------- |
| macOS   | `npm run package -- --ci --bundles app,dmg`      | App bundle and DMG          |
| Windows | `npm run package -- --ci --bundles nsis,msi`     | NSIS installer and MSI      |
| Linux   | `npm run package -- --ci --bundles deb,appimage` | Debian package and AppImage |

Find the packages under `src-tauri/target/release/bundle/`. On macOS, `./build.sh` also provides a local app-only build under `dist/tauri/`. Local Mac builds use an ad hoc signature. Use a Developer ID signature and Apple notarization for direct Mac distribution.

### Root Makefile

Use GNU Make **from the repository root**. Native npm builds above work without Make or Docker.

| Command         | Result                                                                |
| --------------- | --------------------------------------------------------------------- |
| `make help`     | List the available targets.                                           |
| `make macos`    | Build the Mac app and DMG on a Mac with the native toolchain.         |
| `make windows`  | Cross-compile an unsigned Windows x64 installer with Docker Buildx.   |
| `make linux`    | Build a Debian package for the Docker builder’s architecture.         |
| `make binaries` | Build all three on a Mac with Docker Buildx and the native toolchain. |

These targets write to `dist/binaries/{macos,windows,linux}/`. Use `make binaries OUT=release` to change the output directory. A relative path starts at the repository root.

### Clean older releases

Run `make clean-preview` to see the paths, then `make clean` to permanently remove older desktop packages, source ZIPs, versioned app bundles, checksums and notarization directories. The highest stable `major.minor.patch` found in local build artifacts wins across all platforms. For example, 0.6.10 is newer than 0.6.9. A package version bump alone has no effect.

Build every installer you want to keep first. A newer build for one platform can retire older releases for all platforms. Cleanup stays inside `dist/` and skips symlinks. Older app bundles and signing directories are removed in full, so archive any records you need beforehand.

## Test changes

Run the following after `npm ci`. These checks use simulated accounts and temporary test data.

```sh
npm run build
npm test
cargo test --locked --release --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
```

- Run `node --test Tools/clean-dist.test.mjs` to check cleanup with temporary releases.
- With Google Chrome installed, `npm run test:ui` exercises the interface in a separate browser profile.
- After a native release build, run `node Tools/test-native.mjs` in a desktop session to test the packaged WebView and Rust bridge.

## Find your way around

| Directory                                 | Contents                                                                     |
| ----------------------------------------- | ---------------------------------------------------------------------------- |
| [src/](src/)                              | React and TypeScript interface, composer and frontend tests                  |
| [src-tauri/src/](src-tauri/src/)          | Rust commands, provider APIs, credential storage, posting, history and tests |
| [Resources/](Resources/)                  | Shared validation rules, platform limits and text parser                     |
| [Tools/](Tools/)                          | Build, packaging and smoke-test utilities                                    |
| [Sources/](Sources/) and [Tests/](Tests/) | Earlier Swift implementation and its tests                                   |

Keep account tokens, signing keys and machine-specific settings out of Git. The [desktop workflow](.github/workflows/desktop.yml) builds packages on pull requests, manual runs and version tags.

For support, contact [Faran Works LLC](mailto:support@faran.works).

## License

Post Them all is licensed under the [MIT License](LICENSE). Copyright © 2026 Faran Works LLC.

Third-party components retain their own licenses. See the [text parser notices](Resources/TextParser-Licenses.txt).
