import { readdirSync, statSync, readFileSync, appendFileSync } from "node:fs";
import { join } from "node:path";
const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const formats = {
  nsis: "exe",
  msi: "msi",
  deb: "deb",
  appimage: "AppImage",
  app: "app",
  dmg: "dmg",
};
const files = [];
for (const format of process.argv[2].split(",")) {
  if (!Object.hasOwn(formats, format)) throw Error("Unknown bundle " + format);
  const dir = join(
    "src-tauri/target/release/bundle",
    format === "app" ? "macos" : format,
  );
  const matches = readdirSync(dir).filter((f) =>
    format === "app"
      ? f === "Post Them all.app"
      : f.startsWith("Post Them all_" + version + "_") &&
        f.endsWith("." + formats[format]),
  );
  if (matches.length !== 1)
    throw Error(
      "Expected one " +
        format +
        " bundle for " +
        version +
        ", got " +
        matches.length,
    );
  const file = join(dir, matches[0]);
  const info = statSync(file);
  if (format === "app") {
    if (
      !info.isDirectory() ||
      !statSync(join(file, "Contents/MacOS/post-them-all")).size
    )
      throw Error("Missing app binary");
    // NF-08. Validate the app license separately from third-party notices.
    for (const [name, source] of [
      ["LICENSE.txt", "LICENSE"],
      ["TextParser-Licenses.txt", "Resources/TextParser-Licenses.txt"],
    ]) {
      const packaged = readFileSync(join(file, "Contents/Resources", name));
      if (!packaged.equals(readFileSync(source)))
        throw Error("Incorrect packaged license " + name);
    }
  } else {
    if (!info.isFile() || !info.size) throw Error("Empty installer " + file);
    files.push(file);
  }
  console.log("Verified " + file);
}
if (process.env.GITHUB_OUTPUT)
  appendFileSync(
    process.env.GITHUB_OUTPUT,
    ["paths<<BUNDLES", ...files, "BUNDLES", ""].join("\n"),
  );
