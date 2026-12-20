import "../Resources/TextParser.js";
import { invoke } from "@tauri-apps/api/core";
import rules from "../Resources/limits.json";
export const limits = rules.text;
export const maxBytes = rules.bytes;
export const identity = (profile?: Profile) =>
  profile
    ? (profile.organization ? "organization:" : "account:") + profile.id
    : "";
export function operationId() {
  const data = crypto.getRandomValues(new Uint8Array(16));
  data[6] = (data[6] & 15) | 64;
  data[8] = (data[8] & 63) | 128;
  return Array.from(
    data,
    (v, i) =>
      ([4, 6, 8, 10].includes(i) ? "-" : "") + v.toString(16).padStart(2, "0"),
  ).join("");
}

declare global {
  var postLength: (value: string) => number;
}

export const platforms = ["X", "Facebook", "Instagram", "LinkedIn"] as const;
export type Platform = (typeof platforms)[number];
export type Profile = {
  name: string;
  handle?: string | null;
  id: string;
  organization: boolean;
};
export const accountLabel = (profile: Profile) =>
  [profile.name, profile.handle && "@" + profile.handle, "ID " + profile.id]
    .filter(Boolean)
    .join(" · ");
export type Brand = {
  id: string;
  name: string;
  profiles: Partial<Record<Platform, Profile>>;
};
export type Library = {
  revision: number;
  brands: Brand[];
  active: string;
  notice?: string | null;
  conflicts: Record<string, Platform[]>;
  cleanup?: string | null;
  shared: Record<string, Platform[]>;
  repair: number[];
};
export type Photo = {
  data: string;
  name: string;
  remote?: string;
  ratio: number;
  jpeg: boolean;
};
export type Draft = {
  text: string;
  photo?: Photo;
  selected: Platform[];
  audienceEdited?: boolean;
  preview: Platform;
  batch?: Batch;
};
export type Replay = { id: string; draft: Draft };
export type Outcome = {
  state:
    | "checking"
    | "preparing"
    | "sending"
    | "unknown"
    | "priorSent"
    | "priorUnknown"
    | "matchedSent"
    | "matchedUnknown"
    | "held"
    | "sent"
    | "failed";
  detail?: string;
};
export type Results = Partial<Record<Platform, Outcome>>;
export type Delivery = {
  brand: string;
  platform: Platform;
  account: string;
  started: number;
  postId: string | null;
};
export type History = {
  records: Record<string, Delivery>;
  blocked: boolean;
  warning: string | null;
};
export type Keys = Partial<Record<Platform, string>>;
export type Batch = { postId?: string; results: Results; keys: Keys };
export type Report = Batch & { history: History };
export const fresh = (): Draft => ({
  text: "",
  selected: [...platforms],
  preview: "X",
});
export function toggled(draft: Draft, p: Platform): Draft {
  const remove = draft.selected.includes(p);
  const selected = remove
    ? draft.selected.filter((x) => x !== p)
    : [...draft.selected, p];
  return {
    ...draft,
    selected,
    preview:
      remove && draft.preview === p
        ? (selected[0] ?? p)
        : remove
          ? draft.preview
          : p,
  };
}
// CO-02. Match native Unicode whitespace plus the byte order mark.
// JavaScript trim() alone misses the next-line character U+0085.
export const hasPostText = (text: string) =>
  /[^\p{White_Space}\uFEFF]/u.test(text);
export const lengthOf = (p: Platform, text: string) =>
  p === "X" ? globalThis.postLength(text) : text.length;
// CO-03. The counter and validation share the same weighted X parse.
export function measureDraft({ text, photo, selected }: Draft) {
  let shortest: Platform | undefined;
  let count = 0;
  let problem: string | undefined;
  for (const p of selected) {
    const length = lengthOf(p, text);
    if (!shortest || limits[p] < limits[shortest]) {
      shortest = p;
      count = length;
    }
    if (!problem && length > limits[p])
      problem = "Shorten your post for " + p + " (" + limits[p] + " limit).";
  }
  if (!shortest) count = Array.from(text).length;
  if (!problem && selected.includes("Instagram")) {
    if (!photo?.jpeg || !photo.remote)
      problem = "Instagram needs a public JPEG. Use Image URL.";
    else if (photo.ratio < rules.minRatio || photo.ratio > rules.maxRatio)
      problem = "Use an image between 4:5 and 1.91:1 for Instagram.";
  }
  return { shortest, count, problem };
}
export function payload(d: Draft) {
  return {
    text: d.text,
    image: d.photo?.data.split(",")[1] ?? null,
    remote: d.photo?.remote ?? null,
  };
}
export const matchedReceipt = (results: Results) =>
  Object.values(results).some((result) =>
    ["priorSent", "priorUnknown", "matchedSent", "matchedUnknown"].includes(
      result.state,
    ),
  );
export const failed = (r: Results) =>
  platforms.filter((p) => r[p]?.state === "failed");
export function afterPublish(
  d: Draft,
  response: Results,
  keys: Keys = {},
  postId?: string,
): Draft {
  // RC-04 / PB-07. No request was made. Keep content and preview, and
  // require a fresh audience without linking this draft to a prior receipt.
  if (matchedReceipt(response))
    return { ...d, batch: undefined, selected: [], audienceEdited: true };
  const r = { ...d.batch?.results, ...response };

  const outcomes = Object.values(r);
  if (outcomes.length && outcomes.every((o) => o.state === "sent"))
    return fresh();
  const selected = failed(r);
  return {
    ...d,
    audienceEdited: false,
    batch: {
      postId: postId ?? d.batch?.postId,
      results: r,
      keys: { ...d.batch?.keys, ...keys },
    },
    selected,
    preview:
      selected[0] ??
      platforms.find((p) => r[p]?.state === "unknown") ??
      d.preview,
  };
}
export async function readPhoto(
  data: string,
  name: string,
  remote?: string,
): Promise<Photo> {
  if (!/^data:image\/(jpeg|png);base64,/.test(data))
    throw Error("Choose a JPEG or PNG image.");
  if (!remote) await invoke("validate_image", { image: data.split(",")[1] });
  const img = new Image();
  img.src = data;
  try {
    await img.decode();
  } catch {
    throw Error("This image could not be opened.");
  }
  if (!img.naturalHeight || img.naturalWidth * img.naturalHeight > rules.pixels)
    throw Error("Choose an image up to 50 megapixels.");
  return {
    data,
    name,
    remote,
    ratio: img.naturalWidth / img.naturalHeight,
    jpeg: data.startsWith("data:image/jpeg;"),
  };
}
export const message = (e: unknown) =>
  e instanceof Error ? e.message : String(e);

// Editing the content starts a separate post. The journal retains any unresolved
// deliveries from the previous one, even if the original image is unavailable.
export function editDraft(d: Draft, patch: Partial<Draft>): Draft {
  const changed =
    ("text" in patch && patch.text !== d.text) ||
    ("photo" in patch && patch.photo !== d.photo);
  const next = { ...d, ...patch };
  if (patch.selected) next.audienceEdited = true;
  if (changed) next.batch = undefined;
  return next;
}
export function reviewed(found: boolean): Outcome {
  return found
    ? { state: "sent", detail: "Confirmed by you" }
    : { state: "failed", detail: "You confirmed this post is missing." };
}
