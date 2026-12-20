import { expect, it } from "vitest";
import {
  fresh,
  afterPublish,
  hasPostText,
  editDraft,
  measureDraft,
  type Draft,
  payload,
  toggled,
  lengthOf,
  platforms,
} from "./model";

const issue = (d: Draft) => measureDraft(d).problem;

it("keeps each brand's selections independent", () => {
  const a = fresh(),
    b = toggled(fresh(), "X");
  expect(a.selected).toEqual(platforms);
  expect(b.selected).toEqual(["Facebook", "Instagram", "LinkedIn"]);
  expect(b.preview).toBe("Facebook");
  expect(toggled(b, "X").preview).toBe("X");
});
it("uses weighted X limits without supplying a trusted count", () => {
  expect(lengthOf("X", "https://example.com/this-is-a-long-link")).toBe(23);
  expect(lengthOf("X", "😄")).toBe(2);
  const draft = { ...toggled(fresh(), "Instagram"), text: "漢".repeat(140) };
  expect(payload(draft)).not.toHaveProperty("xLength");
  expect(measureDraft(draft)).toMatchObject({ shortest: "X", count: 280 });
  expect(issue(draft)).toBeUndefined();
  expect(issue({ ...draft, text: draft.text + "!" })).toMatch(/280/);
});
it("applies Instagram requirements only when selected", () => {
  const d = fresh();
  expect(issue(d)).toMatch(/JPEG/);
  expect(issue(toggled(d, "Instagram"))).toBeUndefined();
  const photo = {
    data: "data:image/jpeg;base64,abc",
    name: "photo",
    remote: "https://example.com/photo.jpg",
    jpeg: true,
    ratio: 1,
  };
  expect(issue({ ...d, photo })).toBeUndefined();
  expect(issue({ ...d, photo: { ...photo, ratio: 0.5 } })).toMatch(/4:5/);
  expect(payload({ ...d, photo }).image).toBe("abc");
});
it("keeps the draft and only selects known failures", () => {
  const d = { ...fresh(), text: "hello" };
  const next = afterPublish(d, {
    X: { state: "sent" },
    Facebook: { state: "failed" },
    LinkedIn: { state: "held" },
    Instagram: { state: "unknown" },
  });
  expect(next.text).toBe(d.text);
  expect(next.selected).toEqual(["Facebook"]);
  expect(afterPublish(d, { X: { state: "unknown" } }).selected).toEqual([]);
  const partial = afterPublish(next, { Facebook: { state: "sent" } });
  expect(partial.text).toBe("hello");
  expect(partial.batch?.results.Instagram?.state).toBe("unknown");
  expect(partial.batch?.results.LinkedIn?.state).toBe("held");
  expect(
    afterPublish(partial, {
      Instagram: { state: "sent" },
      LinkedIn: { state: "sent" },
    }),
  ).toEqual(fresh());
});

it("retains a draft and its unresolved key after publishing a failed subset", () => {
  const first = afterPublish(
    {
      ...fresh(),
      text: "Keep this",
      photo: {
        data: "data:image/jpeg;base64,abc",
        jpeg: true,
        ratio: 1,
        name: "original.jpg",
      },
    },
    { X: { state: "unknown" }, Facebook: { state: "failed" } },
    { X: "x-key", Facebook: "fb-key" },
  );
  const second = afterPublish(
    first,
    { Facebook: { state: "sent", detail: "42" } },
    { Facebook: "fb-key" },
  );
  expect(second.text).toBe("Keep this");
  expect(second.photo?.name).toBe("original.jpg");
  expect(second.batch?.keys.X).toBe("x-key");
  expect(second.batch?.results.X?.state).toBe("unknown");
  expect(second.selected).toEqual([]);
  expect(afterPublish(second, { X: { state: "sent" } })).toEqual(fresh());
  expect(afterPublish(second, { X: { state: "failed" } }).selected).toEqual([
    "X",
  ]);
});
import fixtures from "../Resources/validation.json";
import type { Platform } from "./model";
it.each(fixtures)(
  "checks the shared %s boundary for %s × %s",
  (p, unit, n, allowed) => {
    const draft = {
      ...fresh(),
      selected: [p as Platform],
      text: String(unit).repeat(Number(n)),
      photo: {
        jpeg: true,
        ratio: 1,
        data: "",
        name: "",
        remote: "https://example.org/i.jpg",
      },
    };
    expect(!issue(draft)).toBe(allowed);
  },
);

it("unlinks a deleted history entry while preserving draft text and receipts", () => {
  const partial = afterPublish(
    { ...fresh(), text: "Market hours" },
    { X: { state: "sent" }, Facebook: { state: "failed" } },
    { X: "receipt" },
    "original",
  );
  expect(editDraft(partial, { preview: "Facebook" }).batch?.postId).toBe(
    "original",
  );
  const unlinked = editDraft(partial, {
    batch: { ...partial.batch!, postId: undefined },
  });
  expect(unlinked.batch?.postId).toBeUndefined();
  expect(unlinked.batch?.keys.X).toBe("receipt");
  expect(unlinked.text).toBe("Market hours");
  expect(unlinked.selected).toEqual(["Facebook"]);
  expect(editDraft(partial, { text: "A new post" }).batch).toBeUndefined();
});

it("distinguishes a deliberate selection from a fresh default (AC-04)", () => {
  const initial = fresh();
  expect(initial.audienceEdited).toBeFalsy();
  const off = editDraft(initial, { selected: [] });
  const all = editDraft(off, { selected: [...platforms] });
  expect(all.audienceEdited).toBe(true);
  expect(editDraft(all, { text: "" }).audienceEdited).toBe(true);
  expect(afterPublish(all, { X: { state: "sent" } })).toEqual(fresh());
});

it("keeps an unconfirmed post in the draft for review (RC-03)", () => {
  const result = afterPublish(
    { ...fresh(), text: "Open house" },
    { X: { state: "unknown" } },
    { X: "receipt" },
  );
  expect(result.text).toBe("Open house");
  expect(result.batch?.keys.X).toBe("receipt");
  expect(result.selected).toEqual([]);
});

// RC-04 / RC-05 / PB-07. A match does not complete the current draft.
it("requires a new selection without losing a held draft or its preview", () => {
  const d = {
    ...fresh(),
    text: "Keep this caption",
    preview: "LinkedIn" as const,
    photo: {
      data: "data:image/jpeg;base64,abc",
      name: "image.jpg",
      jpeg: true,
      ratio: 1,
    },
  };
  for (const state of [
    "priorSent",
    "priorUnknown",
    "matchedSent",
    "matchedUnknown",
  ] as const) {
    const next = afterPublish(
      d,
      { X: { state }, Facebook: { state: "failed" } },
      { X: "old" },
    );
    expect(next.selected).toEqual([]);
    expect(next.batch).toBeUndefined();
    expect(next.preview).toBe(d.preview);
    expect(payload(next)).toEqual(payload(d));
  }
});

it("recognizes Unicode blank posts without trimming meaningful text (CO-02)", () => {
  for (const text of [
    "",
    " \t\n",
    "\u0085",
    "\u2028\u2029",
    "\uFEFF",
    "\u00a0\u0085\uFEFF",
  ]) {
    expect(hasPostText(text)).toBe(false);
  }
  const text = "\u0085Hello \n";
  expect(hasPostText(text)).toBe(true);
  expect(payload({ ...fresh(), text }).text).toBe(text);
});
