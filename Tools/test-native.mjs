import { execFileSync, spawnSync } from "node:child_process";
import { resolve } from "node:path";
const binary = resolve(
  "src-tauri/target/release",
  process.platform === "darwin"
    ? "bundle/macos/Post Them all.app/Contents/MacOS/post-them-all"
    : process.platform === "win32"
      ? "post-them-all.exe"
      : "post-them-all",
);
// NF-07: Tauri uses the same copyright text for the Mac bundle and About panel.
if (process.platform === "darwin") {
  const contact = execFileSync(
    "plutil",
    [
      "-extract",
      "NSHumanReadableCopyright",
      "raw",
      resolve(binary, "../../Info.plist"),
    ],
    { encoding: "utf8" },
  );
  if (
    !contact.includes("Faran Works LLC") ||
    !contact.includes("support@faran.works")
  )
    throw new Error("About is missing the publisher or support email");
}
const result = spawnSync(binary, ["--smoke-test"], {
  timeout: 45000,
  stdio: "inherit",
  killSignal: "SIGKILL",
});
if (result.error) throw result.error;
// Only a completed WebView -> Rust report exits with this code.
if (result.status !== 42)
  throw new Error("Native bridge smoke test failed, status " + result.status);
console.log("Passed native Tauri bridge check on " + process.platform);
