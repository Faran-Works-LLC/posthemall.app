import { chromium } from "playwright";
import { preview } from "vite";
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
await mkdir(".build", { recursive: true });
const server = await preview({
  preview: { host: "127.0.0.1", port: 15211, strictPort: true },
});
let browser;
try {
  browser = await chromium.launch({
    channel: process.env.BROWSER_CHANNEL || "chrome",
    headless: true,
  });
  const page = await browser.newPage({
    viewport: { width: 1150, height: 770 },
  });
  page.setDefaultTimeout(12000);
  const errors = [];
  page.on("pageerror", (error) => {
    console.error(error);
    errors.push(error);
  });
  await page.addInitScript(() => {
    const channels = ["X", "Facebook", "Instagram", "LinkedIn"];
    const history = {
      records: {},
      blocked: location.search.includes("blocked"),
      warning: null,
    };
    let nextBrandId = 4;
    window.deletions = [];
    const lib = {
      revision: 1,
      repair: [],
      shared: {},
      conflicts: location.search.includes("conflict") ? { 1: ["X"] } : {},
      active: location.search.includes("selection") ? "" : "0",
      brands: ["Brand 1", "Brand 2", "Brand 3", "Brand 4"].map((name, i) => ({
        name,
        id: String(i),
        profiles:
          i !== 1
            ? {}
            : Object.fromEntries(
                channels.map((p) => [
                  p,
                  {
                    name: "Studio North",
                    id: "10",
                    organization: p === "LinkedIn",
                    handle:
                      p === "X" || p === "Instagram" ? "studionorth" : null,
                  },
                ]),
              ),
      })),
    };
    if (location.search.includes("fresh")) lib.brands.splice(1);
    let fail = location.search.includes("startup");
    window.posts = [];
    const saved = location.search.includes("archive")
      ? ["Spring collection", "Market hours"].map((text, index) => ({
          id: "sample" + index,
          created: Date.now() - 86400000 * index,
          text,
          hasImage: index === 0,
          image:
            index === 0 ? document.createElement("canvas").toDataURL() : null,
          remote: null,
          channels: channels.slice(0, index ? 1 : 4).map((platform) => ({
            platform,
            profile: lib.brands[1].profiles[platform],
            state: platform === "Facebook" ? "failed" : "sent",
            updated: Date.now() - 86400000 * index,
            detail: platform === "Facebook" ? "Access expired" : null,
            link: platform === "X" ? "https://x.com/i/web/status/123" : null,
          })),
        }))
      : [];
    if (location.search.includes("namesakes")) {
      // Same displayed name, different Facebook Page. Keep the saved identity.
      lib.brands[1].profiles.Facebook = {
        ...lib.brands[1].profiles.Facebook,
        id: "234567890123456789",
      };
    }
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      unregisterCallback: () => {},
      invoke: async (cmd, args) => {
        if (cmd === "add_brand" || cmd === "rename_brands") {
          const names = cmd === "add_brand" ? [args.name] : args.names;
          if (
            names.some(
              (n) =>
                Array.from(n.trim()).length > 40 ||
                /[\u2028\u2029]/u.test(n.trim()),
            )
          )
            throw Error("Enter a brand name of 1–40 characters on one line.");
        }
        switch (cmd) {
          case "validate_image":
            return;
          case "list_posts": {
            const f = args.filters;
            const posts =
              args.id !== "1"
                ? []
                : saved.filter(
                    (post) =>
                      post.text.toLowerCase().includes(f.query.toLowerCase()) &&
                      (!f.from || post.created >= f.from) &&
                      (!f.until || post.created < f.until) &&
                      post.channels.some(
                        (c) =>
                          (!f.status || c.state === f.status) &&
                          (!f.platform || c.platform === f.platform),
                      ),
                  );
            return structuredClone({ posts, more: false });
          }
          case "get_post":
          case "delete_post": {
            const i = saved.findIndex((p) => p.id === args.postId);
            if (i < 0 || args.id !== "1") throw Error("Invalid brand");
            if (cmd === "get_post") return structuredClone(saved[i]);
            if (!args.confirmed) throw Error("No confirmation");
            saved.splice(i, 1);
            return;
          }
          case "history":
            return structuredClone(history);
          case "restore_history":
            if (location.search.includes("rebuild")) {
              history.records.recovered = {
                brand: lib.active,
                platform: "X",
                account: "Saved account (77)",
                started: 1797200000,
                postId: null,
              };
            }
            history.blocked = false;
            return structuredClone(history);
          case "retry_startup":
            fail = false;
            return;
          case "library":
            if (fail) throw Error("Damaged storage");
            return structuredClone(lib);
          case "select_brand":
            lib.active = args.id;
            return;
          case "add_brand": {
            const name = args.name.trim();
            if (
              lib.brands.some(
                (b) => b.name.toLowerCase() === name.toLowerCase(),
              )
            )
              throw Error("A brand with that name already exists.");
            const id = String(nextBrandId++);
            lib.revision++;
            lib.brands.push({ id, name, profiles: {} });
            lib.active = id;
            return structuredClone(lib);
          }
          case "delete_brand": {
            if (!args.confirmed || args.revision !== lib.revision)
              throw Error("Invalid confirmation");
            window.deletions.push(args.id);
            lib.brands = lib.brands.filter((b) => b.id !== args.id);
            if (lib.active === args.id) lib.active = "";
            lib.revision++;
            return structuredClone(lib);
          }
          case "rename_brands":
            if (args.revision !== lib.revision) throw Error("Stale edit");
            lib.revision++;
            lib.brands.forEach((b, i) => (b.name = args.names[i]));
            return structuredClone(lib);
          case "connect":
            window.login = args.login;
            return {
              ticket: "one",
              profile: { id: "1", name: "Test", handle: "test" },
            };
          case "confirm_connection":
            if (!args.accept) return structuredClone(lib);
            lib.brands.find((b) => b.id === lib.active).profiles.X = {
              id: "1",
              name: "Test",
              handle: "test",
            };
            return structuredClone(lib);
          case "reconcile":
            if (args.batchId !== window.batchId) throw Error("wrong batch");
            window.checked = true;
            return window.delivered;
          case "cancel_operation":
            if (args.operation !== window.batchId)
              throw Error("wrong operation");
            window.release();
            return;
          case "publish": {
            args = args.submission;
            window.batchId = args.batchId;
            if (location.search.includes("slow"))
              await new Promise((resolve) => (window.release = resolve));
            if (
              args.targets.some(
                (p) =>
                  args.expected[p] !==
                  (p === "LinkedIn" ? "organization:" : "account:") + "10",
              )
            )
              throw Error("missing account checks");
            if (location.search.startsWith("?prior")) {
              const state = location.search.slice(1);
              const postId = state === "priorSent" ? "112233" : null;
              history.records.old = {
                brand: args.id,
                platform: "X",
                account: "Studio North (10)",
                started: 1797200000,
                postId,
              };
              return {
                results: { X: { state, detail: postId } },
                keys: { X: "old" },
                history: structuredClone(history),
              };
            }
            if (location.search.startsWith("?matched"))
              return {
                results: {
                  X: { state: location.search.slice(1), detail: "Brand 1" },
                  LinkedIn: { state: "held" },
                },
                keys: {},
                history: structuredClone(history),
              };
            window.posts.push([args.id, args.targets, args.draft.text]);
            if (saved.length) {
              if (args.retryPostId !== "sample0")
                throw Error("Invalid history retry");
              saved[0].channels[1].state = "sent";
              saved[0].channels[1].detail = null;
            }
            const results =
              !saved.length && window.posts.length % 2 === 1
                ? {
                    X: { state: "unknown" },
                    Facebook: { state: "failed", detail: "rejected" },
                    LinkedIn: { state: "sent", detail: "123" },
                  }
                : { Facebook: { state: "sent", detail: "ok" } };
            const keys = {};
            for (const [p, outcome] of Object.entries(results)) {
              keys[p] = "key-" + p;
              if (outcome.state !== "failed")
                history.records[keys[p]] = {
                  brand: args.id,
                  platform: p,
                  account: "Studio North (10)",
                  started: 1797200000,
                  postId: outcome.detail ?? null,
                };
            }
            window.delivered = {
              postId: args.retryPostId,
              results,
              keys,
              history: structuredClone(history),
            };
            if (location.search.includes("lost"))
              throw Error("IPC interrupted");
            return window.delivered;
          }
          case "review":
            if (location.search.includes("lateConfirmation")) {
              history.records[args.key].postId = "998877";
              throw Error("Post history confirms this delivery.");
            }
            if (!history.records[args.key] || history.records[args.key].postId)
              throw Error("invalid delivery");
            if (args.found)
              history.records[args.key].postId = "Confirmed by you";
            else delete history.records[args.key];
            return structuredClone(history);
          case "acknowledge":
            for (const key of args.keys) {
              if (!history.records[key]?.postId)
                throw Error("unconfirmed receipt");
              delete history.records[key];
            }
            return structuredClone(history);
          default:
            throw Error("Unexpected IPC " + cmd);
        }
      },
    };
  });
  await page.goto(server.resolvedUrls.local[0]);
  const button = (name) =>
    page.getByRole("button", { name, exact: typeof name === "string" });
  const click = (name) => button(name).click();
  const editor = page.getByLabel("Post text");
  await editor.waitFor();
  assert.equal(await page.title(), "Post Them all");
  assert.equal(
    (await page.locator(".wordmark").innerText()).trim(),
    "Post Them all",
  );
  const logo = page.locator(".wordmark img");
  await logo.evaluate((img) => img.decode());
  const expectedLogo = await readFile("graphics/web/fold.png", "base64");
  assert.equal(
    await logo.getAttribute("src"),
    "data:image/png;base64," + expectedLogo,
  );
  await page.screenshot({ path: ".build/tauri-main.png" });
  // NF-07. Read the packaged version offline and keep the draft intact.
  await page.setViewportSize({ width: 900, height: 620 });
  await editor.fill("Keep this text");
  await click("Facebook");
  await page.context().setOffline(true);
  await click("About Post Them all");
  const about = page.getByRole("dialog", { name: "About Post Them all" });
  const version = JSON.parse(await readFile("package.json", "utf8")).version;
  const details = await about.innerText();
  for (const value of [
    "Post Them all",
    "Version " + version,
    "Faran Works LLC",
    "support@faran.works",
  ])
    assert.ok(details.includes(value), value);
  await page.screenshot({ path: ".build/about-offline.png" });
  await click("Close");
  assert.equal(await editor.inputValue(), "Keep this text");
  assert.equal(await button("Facebook").getAttribute("aria-pressed"), "false");
  await page.context().setOffline(false);
  await click("Facebook");
  await page.setViewportSize({ width: 1150, height: 770 });
  await editor.fill("First draft");
  await click("Manage brands");
  await page.getByLabel("Brand 2 name").fill("Studio North");
  await click("Save brands");
  await click("Manage channels");
  await click(/X profile/);
  await page.getByPlaceholder("Paste access token").fill("sample");
  await page.getByLabel("X client ID").fill("test-app");
  await page.getByLabel("Refresh token").fill("sample-refresh");
  await click("Verify account");
  await page
    .getByText(/account:1/)
    .first()
    .waitFor();
  await click("Confirm account");
  await page.getByText("Test", { exact: true }).waitFor();
  assert.equal(
    await page.evaluate(() => window.login.refresh),
    "sample-refresh",
  );
  await click("Close");
  assert.equal(await button("X").getAttribute("aria-pressed"), "false");
  await click(/Studio North 4 of 4/);
  await page.getByText("Post to Studio North").waitFor();
  assert.equal(await editor.inputValue(), "");
  await editor.fill("Second draft");
  assert.ok(await button("Publish now").isDisabled());
  await click("Instagram");
  await click("Preview on LinkedIn");
  await page.setViewportSize({ width: 900, height: 620 });
  await page.screenshot({ path: ".build/tauri-small.png" });
  await click("Publish now");
  await click("Retry failed");
  await click("Review");
  await click("I found the post");
  await click("Done");
  assert.deepEqual(await page.evaluate(() => window.posts), [
    ["1", ["X", "Facebook", "LinkedIn"], "Second draft"],
    ["1", ["Facebook"], "Second draft"],
  ]);
  assert.equal(await editor.inputValue(), "");
  await editor.fill("Keep this draft");
  await click("Instagram");
  await click("Publish now");
  await click("Back to draft");
  await click("Publish now");
  await page.getByText("Check delivery", { exact: true }).waitFor();
  await click("Back to draft");
  assert.equal(await editor.inputValue(), "Keep this draft");
  assert.deepEqual(await page.evaluate(() => window.posts[3][1]), ["Facebook"]);
  await click(/Brand 1 1 of 4/);
  await page.getByText("Post to Brand 1").waitFor();
  assert.equal(await editor.inputValue(), "First draft");
  assert.equal(await button(/Deliveries/).count(), 0);
  await click(/Studio North 4 of 4/);
  await click(/Deliveries/);
  await page.screenshot({ path: ".build/tauri-deliveries.png" });
  await click("Review");
  await click("I checked and it’s missing");
  await click("Close");
  assert.equal(await editor.inputValue(), "Keep this draft");
  assert.equal(await button("X").getAttribute("aria-pressed"), "true");
  assert.equal(await button("Facebook").getAttribute("aria-pressed"), "false");
  // AC-04 / CO-01. An audience-only edit is a draft. Reauthorizing
  // the same identity preserves that edit, replacing it does not.
  await page.goto(server.resolvedUrls.local[0] + "?replace");
  await click(/Brand 2 4 of 4/);
  await click("Deselect all");
  await click("X");
  const selectedChannels = () =>
    page
      .locator(".destination[aria-pressed=true]")
      .evaluateAll((nodes) =>
        nodes.map((node) => node.getAttribute("aria-label")),
      );
  async function replaceX() {
    await click("Manage channels");
    await page.locator(".account").first().click();
    await page.getByPlaceholder("Paste access token").fill("sample");
    await click("Verify account");
    await click("Confirm account");
    await button("X Test Manage").waitFor();
    await click("Close");
  }
  await replaceX();
  assert.deepEqual(await selectedChannels(), []);
  await editor.fill("Check destination first");
  assert.ok(await button("Publish now").isDisabled());
  await editor.fill("");
  await click("X");
  await replaceX();
  assert.deepEqual(await selectedChannels(), ["X"]);
  assert.deepEqual(await page.evaluate(() => window.posts), []);

  // RC-01 / RC-03. A late confirmation overrides a stale missing decision.
  for (const deliveries of [true, false]) {
    await page.goto(server.resolvedUrls.local[0] + "?lateConfirmation");
    await click(/Brand 2 4 of 4/);
    await editor.fill("Already sent");
    await click("Instagram");
    await click("Publish now");
    if (deliveries) {
      await click("Back to draft");
      await click(/Deliveries/);
    }
    await click("Review");
    await click("I checked and it’s missing");
    await page.getByText("Published · 998877").waitFor();
    assert.equal(await button("Review").count(), 0);
    assert.equal(await page.evaluate(() => window.posts.length), 1);
    // The recovered ID must also reach the draft before retrying Facebook.
    if (deliveries) {
      await click("Close");
      assert.deepEqual(await selectedChannels(), ["Facebook"]);
      await click("Publish now");
      await button("Done").waitFor();
      await click("Done");
      assert.equal(await editor.inputValue(), "");
      assert.deepEqual(await page.evaluate(() => window.posts[1][1]), [
        "Facebook",
      ]);
    }
  }
  // CO-02. Test a connected destination so a missing account can't hide
  // disagreements between WebView whitespace and native validation.
  await page.goto(server.resolvedUrls.local[0]);
  await click(/Brand 2 4 of 4/);
  await click("Deselect all");
  await click("X");
  for (const blank of [
    " ",
    "\t",
    "\u0085",
    "\u2028\u2029",
    "\ufeff",
    "\u00a0\u0085\ufeff",
  ]) {
    await editor.fill(blank);
    assert.ok(await button("Publish now").isDisabled(), JSON.stringify(blank));
    await page.getByText("Your post will appear here").waitFor();
  }
  await editor.fill("\u0085Hello");
  assert.ok(await button("Publish now").isEnabled());
  await editor.fill("");
  await page.locator('input[type="file"]').setInputFiles({
    name: "photo.png",
    mimeType: "image/png",
    buffer: Buffer.from(
      await page.evaluate(
        () => document.createElement("canvas").toDataURL().split(",")[1],
      ),
      "base64",
    ),
  });
  await page.getByLabel("Remove image").waitFor();
  assert.ok(await button("Publish now").isEnabled());
  assert.deepEqual(await page.evaluate(() => window.posts), []);

  // PB-01 / PB-07 / RC-05. Dismissal only removes its own receipt.
  for (const chooseInstagram of [true, false]) {
    await page.goto(server.resolvedUrls.local[0] + "?dismiss");
    await click(/Brand 2 4 of 4/);
    await editor.fill("Keep my choices");
    await click("Instagram");
    await click("Publish now");
    await click("Back to draft");
    await click("Facebook");
    if (chooseInstagram) await click("Instagram");
    await click("Preview on LinkedIn");
    const expected = chooseInstagram ? ["Instagram"] : [];
    assert.deepEqual(await selectedChannels(), expected);
    await click(/Deliveries/);
    await click("Dismiss");
    await click("Close");
    assert.deepEqual(await selectedChannels(), expected);
    assert.equal(
      await button("Preview on LinkedIn").getAttribute("aria-pressed"),
      "true",
    );
    assert.equal(await editor.inputValue(), "Keep my choices");
    assert.deepEqual(await page.evaluate(() => window.posts), [
      ["1", ["X", "Facebook", "LinkedIn"], "Keep my choices"],
    ]);
  }
  // RC-04 / RC-05 / PB-07. A single local match keeps the receipt and draft.
  for (const state of ["priorSent", "priorUnknown"]) {
    await page.goto(server.resolvedUrls.local[0] + "?" + state);
    await click(/Brand 2 4 of 4/);
    await click("Deselect all");
    await click("X");
    await editor.fill("Earlier post");
    await click("Publish now");
    await page.getByText("Nothing new was sent").waitFor();
    await page
      .getByText(
        state === "priorSent"
          ? /Already published · 112233/
          : /earlier delivery is uncertain/,
      )
      .waitFor();
    assert.equal(await button("Done").count(), 0);
    assert.equal(await button("Retry failed").count(), 0);
    await click("Back to draft");
    assert.equal(await editor.inputValue(), "Earlier post");
    assert.deepEqual(await selectedChannels(), []);
    assert.ok(await button("Publish now").isDisabled());
    await click(/Deliveries/);
    if (state === "priorSent") {
      await page.getByText("Published · 112233").waitFor();
      await click("Dismiss");
    } else {
      await button("Review").waitFor();
    }
    await click("Close");
    assert.equal(await editor.inputValue(), "Earlier post");
    assert.deepEqual(await selectedChannels(), []);
    assert.deepEqual(await page.evaluate(() => window.posts), []);
  }
  for (const state of ["matchedSent", "matchedUnknown"]) {
    await page.goto(server.resolvedUrls.local[0] + "?" + state);
    await click(/Brand 2 4 of 4/);
    await editor.fill("Same content");
    await click("Instagram");
    await click("Facebook");
    await click("Publish now");
    await page.getByText(/Switch to “Brand 1” and open Deliveries/).waitFor();
    await page
      .getByText(
        state === "matchedSent" ? /Already published/ : /Delivery uncertain/,
      )
      .waitFor();
    await page.getByText(/Skipped/).waitFor();
    assert.equal(await button("Review").count(), 0);
    assert.equal(await button("Dismiss").count(), 0);
    assert.equal(await button("Retry failed").count(), 0);
    await click("Back to draft");
    assert.deepEqual(await selectedChannels(), []);
    assert.equal(await editor.inputValue(), "Same content");
  }
  await page.goto(server.resolvedUrls.local[0] + "?blocked");
  await click(/Publishing paused/);
  assert.ok(await button("Resume publishing").isDisabled());
  await page.getByRole("checkbox").check();
  await click("Resume publishing");
  await page.getByRole("dialog").waitFor({ state: "hidden" });
  assert.equal(await button(/Publishing paused/).count(), 0);
  // NF-03 / RC-03. Offer review immediately after resuming.
  await page.goto(server.resolvedUrls.local[0] + "?blocked-rebuild");
  await click(/Publishing paused/);
  await page.getByRole("checkbox").check();
  await click("Resume publishing");
  await page.getByText("X · Saved account (77)").waitFor();
  await click("Review");
  await click("I found the post");
  await page.getByText("Published · Confirmed by you").waitFor();
  assert.deepEqual(await page.evaluate(() => window.posts), []);
  await page.goto(server.resolvedUrls.local[0] + "?conflict");
  await click(/Brand 2 4 of 4/);
  await page.getByText("Post to Brand 2").waitFor();
  await editor.fill("Owner check");
  await click("Instagram");
  assert.ok(await button("Publish now").isDisabled());
  await click("Resolve X ownership");
  await page.getByText(/multiple brands/).waitFor();
  await click("Close");
  await click("X");
  assert.ok(await button("Publish now").isEnabled());
  await page.goto(server.resolvedUrls.local[0] + "?startup&selection");
  await click("Retry opening");
  await page.getByText("Choose a brand").waitFor();
  assert.equal(await button("Publish now").count(), 0);
  await click("Brand 2");
  await editor.waitFor();
  assert.equal(await page.title(), "Post Them all");
  assert.equal(
    (await page.locator(".wordmark").innerText()).trim(),
    "Post Them all",
  );
  await page.goto(server.resolvedUrls.local[0] + "?slow&lost");
  await click(/Brand 2 4 of 4/);
  await editor.fill("Interrupted");
  await click("Instagram");
  await click("Publish now");
  await click("Hide");
  assert.ok(await editor.isDisabled());
  await click("Show progress");
  await click("Stop unsent posts");
  await page.getByText("Check delivery", { exact: true }).waitFor();
  assert.ok(await page.evaluate(() => window.checked));
  await page.getByText("Published · 123").waitFor();
  await page.goto(server.resolvedUrls.local[0] + "?fresh");
  await editor.fill("Starter draft");
  await click("X");
  await page.screenshot({ path: ".build/one-brand.png" });
  await click("Add brand");
  assert.ok(await button("Create brand").isDisabled());
  const name = page.getByRole("textbox", { name: "Brand name", exact: true });
  // BR-02. Let the native validator see the whole name.
  for (const invalid of ["x".repeat(41), "Rose\u2028Studio"]) {
    await name.fill(invalid);
    await click("Create brand");
    await page.getByText(/1–40 characters/).waitFor();
    assert.equal(await name.inputValue(), invalid);
  }
  await name.fill("brand 1");
  await click("Create brand");
  await page.getByText(/already exists/).waitFor();
  await click("Cancel");
  for (let i = 2; i <= 10; i++) {
    await click("Add brand");
    await name.fill("Studio " + i);
    await click("Create brand");
    await page.getByText("Post to Studio " + i, { exact: true }).waitFor();
    assert.equal(await editor.inputValue(), "");
    assert.ok(await button("Publish now").isDisabled());
    assert.equal(await button("X").getAttribute("aria-pressed"), "true");
    assert.equal(await page.locator(".brands button").count(), i);
  }
  await editor.fill("Tenth draft");
  await page.waitForFunction(() => {
    const el = document.querySelector(".brands");
    return el.scrollLeft + el.clientWidth >= el.scrollWidth - 1;
  });
  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth),
    900,
  );
  await page.screenshot({ path: ".build/ten-brands.png" });
  await click("Manage brands");
  const renameField = page.getByLabel("Brand 10 name");
  for (const invalid of ["🌿".repeat(41), "Rose\u2029Studio"]) {
    await renameField.fill(invalid);
    await click("Save brands");
    await page.getByText(/1–40 characters/).waitFor();
    assert.equal(await renameField.inputValue(), invalid);
  }
  await renameField.fill("West Studio");
  await click("Save brands");
  await page.getByText("Post to West Studio").waitFor();
  assert.equal(await editor.inputValue(), "Tenth draft");
  await click("Previous brands");
  await page.waitForFunction(
    () =>
      document
        .querySelector(".brands button:last-child")
        .getBoundingClientRect().right > innerWidth,
  );
  await click(/Brand 1 0 of 4/);
  await page.getByText("Post to Brand 1").waitFor();
  assert.equal(await editor.inputValue(), "Starter draft");
  assert.equal(await button("X").getAttribute("aria-pressed"), "false");
  await click(/West Studio 0 of 4/);
  await page.getByText("Post to West Studio").waitFor();
  assert.equal(await editor.inputValue(), "Tenth draft");
  await page.goto(server.resolvedUrls.local[0] + "?manage");
  await editor.fill("Keep the first draft");
  await click("Manage brands");
  await page.screenshot({ path: ".build/manage-brands.png" });
  await click("Delete Brand 2");
  const confirmation = page.getByRole("dialog", { name: "Delete brand" });
  await confirmation.waitFor();
  for (const p of ["X", "Facebook", "Instagram", "LinkedIn"]) {
    await confirmation.getByText(p, { exact: true }).waitFor();
  }
  await page.screenshot({ path: ".build/confirm-brand.png" });
  await click("Cancel");
  await click("Delete Brand 2");
  await page.keyboard.press("Escape");
  await page.getByRole("dialog", { name: "Manage brands" }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.deletions), []);
  await click("Delete Brand 2");
  await click("Delete brand");
  await confirmation.waitFor({ state: "hidden" });
  assert.deepEqual(await page.evaluate(() => window.deletions), ["1"]);
  assert.equal(await page.locator(".brands button").count(), 3);
  assert.equal(await editor.inputValue(), "Keep the first draft");
  await click("Manage brands");
  await click("Delete Brand 1");
  await click("Delete brand");
  await page.getByText("Choose a brand").waitFor();
  await click("Brand 3");
  await page.getByText("Post to Brand 3").waitFor();
  await page.goto(server.resolvedUrls.local[0] + "?fresh");
  await editor.fill("Delete this draft");
  await click("Manage brands");
  await click("Delete Brand 1");
  await click("Delete brand");
  await page.getByText("Add your first brand").waitFor();
  await click("Add brand");
  await name.fill("Replacement");
  await click("Create brand");
  await page.getByText("Post to Replacement").waitFor();
  assert.equal(await editor.inputValue(), "");
  await click("Manage brands");
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Add brand" })
    .click();
  await name.fill("Additional");
  await click("Create brand");
  await page.getByText("Post to Additional").waitFor();
  // CO-01 / HI-01 / HI-04 / NF-05. Same name, different Page IDs.
  await page.setViewportSize({ width: 900, height: 620 });
  await page.goto(server.resolvedUrls.local[0] + "?archive-namesakes");
  await click(/Brand 2 4 of 4/);
  const currentPage = button("Facebook").getByText("ID 234567890123456789");
  await currentPage.waitFor();
  const tops = await page
    .locator(".destination .row")
    .evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().top));
  assert.equal(new Set(tops).size, 1);
  assert.ok(
    await currentPage.evaluate((node) => node.scrollWidth <= node.clientWidth),
  );
  await click("Post history");
  await page.locator(".post-row").first().click();
  const pageDetails = page
    .locator(".past-channel")
    .filter({ hasText: "Facebook" });
  await pageDetails.getByText("Facebook · Studio North · ID 10").waitFor();
  await pageDetails
    .getByText(/Current account · Studio North · ID 234567890123456789/)
    .waitFor();
  assert.ok(await button("Retry failed").isDisabled());
  assert.deepEqual(await page.evaluate(() => window.posts), []);
  await page.goto(server.resolvedUrls.local[0] + "?archive");
  await click("Post history");
  await page.getByText("No posts saved yet").waitFor();
  await click("Close");
  await click(/Brand 2 4 of 4/);
  await page.getByText("Post to Brand 2").waitFor();
  await editor.fill("Unrelated draft");
  await click("Post history");
  const rows = page.locator(".post-row");
  await rows.nth(1).waitFor();
  await page.screenshot({ path: ".build/post-list.png" });
  await page.getByLabel("Search posts").fill("market");
  await rows.filter({ hasText: "Market hours" }).waitFor();
  assert.equal(await rows.count(), 1);
  await page.getByLabel("Platform", { exact: true }).selectOption("Facebook");
  await page.getByText("No matching posts").waitFor();
  await click("Clear filters");
  await page.getByLabel("Status", { exact: true }).selectOption("failed");
  await rows.first().waitFor();
  assert.equal(await rows.count(), 1);
  await rows.first().click();
  await page.locator(".post-detail img").waitFor();
  await page.screenshot({ path: ".build/post-detail.png" });
  await click("Expand photo");
  await click("Collapse photo");
  await click("Retry failed");
  await page
    .locator(".post-confirm")
    .getByText(/Facebook .*Studio North · ID 10/)
    .waitFor();
  await click("Publish failed channels");
  await click("Back to history");
  assert.deepEqual(await page.evaluate(() => window.posts), [
    ["1", ["Facebook"], "Spring collection"],
  ]);
  await click("Close");
  assert.equal(await editor.inputValue(), "Unrelated draft");
  await click("Post history");
  await rows.first().click();
  await page.locator(".post-detail").waitFor();
  assert.equal(await button("Retry failed").count(), 0);
  await click("Duplicate");
  await click("Cancel");
  await click("Duplicate");
  await click("Replace draft");
  await page.getByRole("dialog").waitFor({ state: "hidden" });
  assert.equal(await editor.inputValue(), "Spring collection");
  await click("Post history");
  await rows.first().click();
  await click("Delete");
  await click("Cancel");
  await click("Delete");
  await click("Delete from history");
  await rows.first().waitFor();
  assert.equal(await rows.count(), 1);
  await click("Close");
  assert.equal(await editor.inputValue(), "Spring collection");
  if (process.env.CAPTURE_WEBSITE) {
    await page.goto(server.resolvedUrls.local[0]);
    await page.setViewportSize({ width: 1150, height: 770 });
    await click("Manage brands");
    for (const [index, label] of [
      "West Garden",
      "Studio North",
      "Field Notes",
      "The Print Shop",
    ].entries()) {
      await page.getByLabel("Brand " + (index + 1) + " name").fill(label);
    }
    await click("Save brands");
    await click(/Studio North 4 of 4/);
    await page.getByText("Post to Studio North").waitFor();
    await editor.fill(
      "Our studio doors are open this Saturday from 10 to 4. Drop by for a tour, try the letterpress and take home a print you made yourself.",
    );
    await click("Instagram");
    await click("Preview on LinkedIn");
    await page.screenshot({ path: ".build/composer.png" });
  }
  assert.deepEqual(errors, []);
  console.log("Passed desktop UI flow with simulated Tauri commands");
} finally {
  await browser?.close();
  await server.close();
}
