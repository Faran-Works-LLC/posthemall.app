import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "desktop clean "));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const script = join(root, "code/Tools/clean-dist.mjs");
  mkdirSync(dirname(script), { recursive: true });
  copyFileSync(new URL("./clean-dist.mjs", import.meta.url), script);
  const path = (name) => join(root, "code/dist", name);
  function add(name, data = "sample") {
    mkdirSync(dirname(path(name)), { recursive: true });
    writeFileSync(path(name), data);
  }
  const run = (...args) =>
    execFileSync(process.execPath, [script, ...args], {
      cwd: root,
      encoding: "utf8",
    });
  return { add, run, path, has: (name) => existsSync(path(name)) };
}

test("preview and clean choose one numeric release, regardless of write order", (t) => {
  const { add, run, has } = fixture(t);
  const keep = [
    "Post Them all_0.6.10_source.zip",
    "binaries/windows/Post Them all_0.6.10_x64-setup.exe",
    "binaries/linux/Post Them all_0.6.10_arm64.deb",
    "binaries/macos/Post Them all_0.6.10_aarch64.dmg",
    "notarization/0.6.10/stapled/post-them-all-0.6.10-macos-arm64.dmg",
    "notarization/0.6.10/status.json",
    "SHA256SUMS-0.6.10",
  ];
  const remove = [
    "SocialPost_0.5.4_source.zip",
    "Post Them all_0.6.9_source.zip",
    "windows/Post Them all_0.6.9_x64-setup.exe",
    "linux/SocialPost_0.6.0_arm64.deb",
    "binaries/macos/Post Them all_0.6.9_aarch64.dmg",
    "notarization/0.6.9/submitted/old.dmg",
    "developer-id-0.6.9.Ab1234/volume/app",
    "SHA256SUMS-0.6.9",
  ];
  for (const name of [...keep, ...remove]) add(name);
  add("SHA256SUMS", "a".repeat(64) + "  " + remove[0] + "\n");
  const plist = "tauri/SocialPost.app/Contents/Info.plist";
  add(plist, "<key>CFBundleShortVersionString</key>\n<string>0.6.0</string>");
  remove.push(plist, "SHA256SUMS");
  assert.match(run(), /Would remove/);
  assert.ok(remove.every(has));
  assert.match(run("--apply"), /Keeping desktop release 0\.6\.10/);
  for (const file of keep) assert.ok(has(file), file);
  for (const file of remove) assert.ok(!has(file), file);
  assert.doesNotMatch(run("--apply"), /Removing/);
});

test("missing dist, unrelated files, prereleases and incomplete signing work are safe", (t) => {
  const { add, run, has } = fixture(t);
  assert.doesNotThrow(() => run("--apply"));
  const keep = [
    "SHA256SUMS-0.6.1",
    "notarization/0.6.2/status.json",
    "other/APP_0.1.0.zip",
    "Post Them all_0.8.0-beta_source.zip",
    "post-them-all-0.8.0-beta-macos-arm64.dmg",
    "macos/Post Them all.app/Contents/Info.plist",
    "SHA256SUMS",
    "../../website/downloads/post-them-all-0.5.0-macos-arm64.dmg",
  ];
  for (const file of keep) add(file);
  assert.match(run("--apply"), /Nothing removed/);
  add("Post Them all_0.6.0_source.zip");
  assert.match(run("--apply"), /Keeping desktop release 0\.6\.0/);
  for (const file of keep) assert.ok(has(file), file);
});

test("never follow linked output directories", (t) => {
  const { add, run, has, path } = fixture(t);
  const target = "../shared/Post Them all_0.1.0_source.zip";
  add(target);
  add("../shared/Post Them all_0.2.0_source.zip");
  symlinkSync(path("../shared"), path(""), "junction");
  run("--apply");
  assert.ok(has(target));
  unlinkSync(path(""));
  add("Post Them all_0.3.0_source.zip");
  symlinkSync(path("../shared"), path("binaries"), "junction");
  run("--apply");
  assert.ok(has(target));
});
