import { lstatSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

// Always scope cleanup to the desktop build tree, independent of cwd and OUT.
const dist = fileURLToPath(new URL("../dist", import.meta.url));
const apply = process.argv[2] === "--apply";
const versions = new Intl.Collator("en", { numeric: true });
const artifacts = new Map();
const stable = /^\d+\.\d+\.\d+$/;
const packageName =
  /^(?:Post Them all|SocialPost)_(\d+\.\d+\.\d+)_(?:source\.zip|[\w.-]+\.(?:dmg|exe|msi|deb|AppImage))$/;
const publicName =
  /^post-them-all[-_](\d+\.\d+\.\d+)(?:-macos-[\w]+\.dmg|-windows-[\w]+-setup\.exe|_[\w]+\.deb)$/;

function fileVersion(name) {
  return packageName.exec(name)?.[1] ?? publicName.exec(name)?.[1];
}

function appVersion(path) {
  const contents = join(path, "Contents");
  if (!lstatSync(contents, { throwIfNoEntry: false })?.isDirectory()) return;
  const plist = join(contents, "Info.plist");
  if (!lstatSync(plist, { throwIfNoEntry: false })?.isFile()) return;
  return /<key>CFBundleShortVersionString<\/key>\s*<string>(\d+\.\d+\.\d+)<\/string>/.exec(
    readFileSync(plist, "utf8"),
  )?.[1];
}

// Legacy checksum lists had no version in their name. Only remove a list
// when every line identifies the same older release.
function manifestVersion(path) {
  const lines = readFileSync(path, "utf8").trim().split(/\r?\n/);
  const releases = lines.map((line) => {
    const name = /^[a-f0-9]{64} [ *](?:[\w-]+\/)*([^/]+)$/.exec(line)?.[1];
    return name && fileVersion(name);
  });
  if (releases.every((v) => v === releases[0])) return releases[0];
}

const metadata = new Map();

// Descend only through known build directories. Dirent checks skip symlinks.
function scan(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const { name } = entry;
    const path = join(dir, name);
    if (entry.isFile()) {
      const version = fileVersion(name);
      if (version) artifacts.set(path, version);
      if (dir === dist) {
        const checksum =
          name === "SHA256SUMS"
            ? manifestVersion(path)
            : /^SHA256SUMS-(\d+\.\d+\.\d+)$/.exec(name)?.[1];
        if (checksum) metadata.set(path, checksum);
      }
    } else if (entry.isDirectory()) {
      if (/^(Post Them all|SocialPost)\.app$/.test(name)) {
        const version = appVersion(path);
        if (version) artifacts.set(path, version);
      } else if (dir === join(dist, "notarization") && stable.test(name)) {
        metadata.set(path, name);
      } else if (dir === dist && /^(binaries|notarization|tauri)$/.test(name)) {
        scan(path);
      } else if (
        (dir === dist || dir === join(dist, "binaries")) &&
        /^(macos|linux|windows)$/.test(name)
      ) {
        scan(path);
      } else if (dir === dist) {
        const version = /^developer-id-(\d+\.\d+\.\d+)\.[a-zA-Z0-9]{6}$/.exec(
          name,
        )?.[1];
        if (version) metadata.set(path, version);
      }
    }
  }
}

function clean() {
  if (!lstatSync(dist, { throwIfNoEntry: false })?.isDirectory()) {
    console.log("No local dist directory to clean.");
    return;
  }
  scan(dist);
  // A checksum or an unfinished signing workspace is not a release.
  const latest = [...artifacts.values()].sort(versions.compare).at(-1);
  if (!latest) {
    console.log("No versioned desktop builds found. Nothing removed.");
    return;
  }
  console.log("Keeping desktop release " + latest);
  for (const [path, version] of [...artifacts, ...metadata]) {
    if (versions.compare(version, latest) >= 0) continue;
    console.log(apply ? "Removing" : "Would remove", path);
    if (apply) rmSync(path, { recursive: true });
  }
}

clean();
