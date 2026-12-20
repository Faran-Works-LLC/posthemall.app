(async () => {
  const call = (cmd, args = {}) => window.__TAURI_INTERNALS__.invoke(cmd, args);
  // A background WebView may throttle repeated polling timers.
  const check = (condition, description) =>
    new Promise((resolve, reject) => {
      const observer = new MutationObserver(inspect);
      const timer = setTimeout(() => finish(Error(description)), 10000);
      function finish(error) {
        clearTimeout(timer);
        observer.disconnect();
        document.removeEventListener("load", inspect, true);
        if (error) reject(error);
        else resolve();
      }
      function inspect() {
        try {
          if (condition()) finish();
        } catch (error) {
          finish(error);
        }
      }
      observer.observe(document, {
        subtree: true,
        childList: true,
        attributes: true,
        characterData: true,
      });
      document.addEventListener("load", inspect, true);
      inspect();
    });
  try {
    const lib = await call("library");
    if (lib.brands.length !== 1 || lib.brands[0].name !== "Brand 1")
      throw Error("library");
    await check(
      () => document.querySelectorAll(".brands button").length === 1,
      "brand tabs",
    );
    await check(
      () => document.querySelector(".wordmark img")?.naturalWidth === 128,
      "Fold logo",
    );
    const record = (await call("history")).records.sample;
    if (!record || record.postId !== null)
      throw Error("missing initial delivery");
    const click = (label) =>
      Array.from(document.querySelectorAll("button"))
        .find((btn) => btn.textContent.includes(label))
        .click();
    document.querySelector('button[aria-label="About Post Them all"]').click();
    await check(
      () => document.querySelector("dialog[open] .about-app"),
      "open About",
    );
    const about = document.querySelector(".about-app").innerText;
    for (const expected of [
      "Post Them all",
      "Faran Works LLC",
      "support@faran.works",
      "Version " + (await call("plugin:app|version")),
    ]) {
      if (!about.includes(expected))
        throw Error("Missing About detail: " + expected);
    }
    document.querySelector(".about-app button").click();
    await check(() => !document.querySelector("dialog"), "close About");
    click("Post history");
    await check(() => document.querySelector(".post-row"), "history");
    click("History sample");
    await check(() => document.querySelector(".post-detail"), "post detail");
    click("Delete");
    await check(
      () => document.querySelector(".post-confirm"),
      "confirm history deletion",
    );
    click("Delete from history");
    await check(() => document.querySelector(".post-empty"), "delete history");
    document.querySelector('dialog button[aria-label="Close"]').click();
    await check(() => !document.querySelector("dialog"), "close history");
    click("Deliveries");
    await check(
      () => document.querySelector("dialog[open] .receipt"),
      "open deliveries",
    );
    click("Review");
    await check(() => document.querySelector("dialog .stack"), "review state");
    click("I found the post");
    await check(
      () => document.body.textContent.includes("Confirmed by you"),
      "save review",
    );
    if ((await call("history")).records.sample.postId !== "Confirmed by you")
      throw Error("review failed");
    click("Dismiss");
    await check(
      () => !document.querySelector("dialog .receipt"),
      "acknowledge",
    );
    document.querySelector("dialog button.icon").click();
    await check(() => !document.querySelector("dialog"), "close");
    for (let i = 2; i <= 6; i++) {
      click("Add brand");
      await check(
        () => document.querySelector("dialog[open] input"),
        "add brand form",
      );
      const input = document.querySelector("dialog input");
      Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      ).set.call(input, "Brand " + i);
      input.dispatchEvent(new Event("input", { bubbles: true }));
      await check(
        () => document.querySelector("dialog button.primary:not(:disabled)"),
        "submit enabled",
      );
      click("Create brand");
      await check(
        () =>
          document.body.textContent.includes("Post to Brand " + i) &&
          !document.querySelector("dialog"),
        "create brand " + i,
      );
    }
    const updated = await call("library");
    if (
      updated.brands.length !== 6 ||
      updated.active !== updated.brands[5].id ||
      new Set(updated.brands.map((b) => b.id)).size !== 6
    )
      throw Error("added brands");
    document.querySelectorAll(".brands button")[1].click();
    await check(
      () => document.body.textContent.includes("Post to Brand 2"),
      "switch brand",
    );
    if ((await call("library")).active !== updated.brands[1].id)
      throw Error("native active state");
    click("Manage brands");
    await check(
      () => document.querySelector("dialog[open] input"),
      "edit brands",
    );
    document
      .querySelector('dialog button[aria-label="Delete Brand 3"]')
      .click();
    await check(
      () =>
        document.querySelector(
          'dialog[aria-label="Delete brand"] button.danger',
        ),
      "confirm deletion",
    );
    click("Cancel");
    await check(
      () => document.querySelector('dialog[aria-label="Manage brands"] input'),
      "cancel deletion",
    );
    if ((await call("library")).brands.length !== 6)
      throw Error("cancel removed a brand");
    if (window.postLength("🚀") !== 2) throw Error("parser");
    await call("report", { status: "ok" });
  } catch (e) {
    await call("report", { status: String(e) });
  }
})();
