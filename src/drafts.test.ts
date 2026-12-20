import { expect, it } from "vitest";
import { afterAccountChange, afterReview, planPublish } from "./drafts";
import {
  afterPublish,
  editDraft,
  fresh,
  type Brand,
  type History,
} from "./model";

const partial = afterPublish(
  { ...fresh(), text: "Opening on Friday" },
  { X: { state: "unknown" }, Facebook: { state: "failed" } },
  { X: "receipt" },
  "original",
);

const history: History = {
  records: {
    receipt: {
      brand: "a",
      platform: "X",
      account: "Studio",
      started: 1,
      postId: "998877",
    },
  },
  blocked: false,
  warning: null,
};

it("keeps a failed-only retry on the original row and separates a new destination (HI-04)", () => {
  const retry = planPublish(partial);
  expect(retry.targets).toEqual(["Facebook"]);
  expect(retry.retryPostId).toBe("original");
  expect(retry.priorKeys.X).toBe("receipt");
  const expanded = editDraft(partial, { selected: ["Facebook", "LinkedIn"] });
  const separate = planPublish(expanded);
  expect(separate.source.batch).toBeUndefined();
  expect(separate.previous).toEqual({});
  expect(separate.retryPostId).toBeUndefined();
  expect(partial.batch?.postId).toBe("original");
});

it("keeps a retry from post history independent of the composer (HI-04 / RC-02)", () => {
  const archived = {
    id: "past",
    draft: editDraft(fresh(), { text: "Saved post", selected: ["X"] }),
  };
  const attempt = planPublish(partial, archived, {
    results: { X: { state: "failed" }, Facebook: { state: "sent" } },
    keys: {},
  });
  expect(attempt.targets).toEqual(["X"]);
  expect(attempt.retryPostId).toBe("past");
  expect(attempt.source.text).toBe("Saved post");
  expect(partial.text).toBe("Opening on Friday");
});

it("keeps the recovered post ID and never retries a confirmed channel (RC-03)", () => {
  const updated = afterReview(partial, history, "receipt", true);
  expect(updated.batch?.results.X).toEqual({ state: "sent", detail: "998877" });
  expect(updated.selected).toEqual(["Facebook"]);
  expect(afterPublish(updated, { Facebook: { state: "sent" } })).toEqual(
    fresh(),
  );
  expect(afterReview(partial, history, "old", true)).toBe(partial);
  expect(partial.batch?.results.X?.state).toBe("unknown");
});

it("respects an audience edited while an older delivery was unresolved (RC-05)", () => {
  const waiting = afterPublish(partial, { Facebook: { state: "sent" } });
  const edited = editDraft(waiting, {
    selected: ["LinkedIn"],
    preview: "LinkedIn",
  });
  const next = afterReview(edited, history, "receipt", true);
  expect(next.batch).toBeUndefined();
  expect(next.selected).toEqual(["LinkedIn"]);
  expect(next.preview).toBe("LinkedIn");
  expect(next.text).toBe(edited.text);
  const dismissed = afterReview(edited, { ...history, records: {} }, "receipt");
  expect(dismissed.batch?.keys).toEqual({});
  expect(dismissed.selected).toEqual(edited.selected);
  expect(dismissed.preview).toBe("LinkedIn");
});

it("removes only a replacement identity from a partial draft (AC-04)", () => {
  const profile = { id: "123", name: "Old", organization: false };
  const brand: Brand = {
    id: "a",
    name: "Studio",
    profiles: { Facebook: profile },
  };
  expect(afterAccountChange(partial, brand, brand)).toBe(partial);
  const changed = afterAccountChange(partial, brand, {
    ...brand,
    profiles: { Facebook: { ...profile, id: "456" } },
  });
  expect(changed.selected).toEqual([]);
  expect(changed.batch?.results.Facebook).toBeUndefined();
  expect(changed.batch?.keys.X).toBe("receipt");
  expect(partial.batch?.results.Facebook?.state).toBe("failed");
});
