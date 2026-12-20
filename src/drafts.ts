import {
  afterPublish,
  failed,
  identity,
  platforms,
  reviewed,
  type Batch,
  type Brand,
  type Draft,
  type History,
  type Replay,
} from "./model";

// HI-04 / RC-02. Only failures from the same attempt can update its row.
// A new destination starts a separate attempt with no inherited receipts.
export function planPublish(draft: Draft, archived?: Replay, retry?: Batch) {
  let source = archived?.draft ?? draft;
  const targets = retry ? failed(retry.results) : source.selected;
  if (
    !archived &&
    !retry &&
    source.batch &&
    targets.some((p) => source.batch?.results[p]?.state !== "failed")
  ) {
    source = { ...source, batch: undefined };
  }
  const prior = retry ?? source.batch;
  return {
    source,
    targets,
    retryPostId: archived?.id ?? prior?.postId,
    previous: prior?.results ?? {},
    priorKeys: prior?.keys ?? {},
  };
}

// AC-04. A replacement identity never inherits an intentional selection
// or retry from its predecessor. A token renewal keeps the same identity.
export function afterAccountChange(
  draft: Draft,
  before: Brand,
  after?: Brand,
): Draft {
  if (!(draft.audienceEdited || draft.text || draft.photo || draft.batch))
    return draft;
  const changed = platforms.filter(
    (p) => identity(before.profiles[p]) !== identity(after?.profiles[p]),
  );
  if (!changed.length) return draft;
  const selected = draft.selected.filter((p) => !changed.includes(p));
  const batch = draft.batch && copyBatch(draft.batch);
  if (batch) {
    for (const p of changed) {
      delete batch.keys[p];
      delete batch.results[p];
    }
  }
  return {
    ...draft,
    selected,
    batch,
    audienceEdited: true,
    preview: selected[0] ?? draft.preview,
  };
}

function copyBatch(batch: Batch): Batch {
  return { ...batch, keys: { ...batch.keys }, results: { ...batch.results } };
}

// RC-03 / RC-05. A review may refer to a different draft or session.
// A dismissal removes the ticket only. Never reselect a channel after
// the publisher has deliberately edited the audience.
export function afterReview(
  draft: Draft,
  log: History,
  key: string,
  found?: boolean,
): Draft {
  if (!draft.batch) return draft;
  const platform = platforms.find((p) => draft.batch?.keys[p] === key);
  if (!platform) return draft;
  const batch = copyBatch(draft.batch);
  const record = log.records[key];
  if (!record) delete batch.keys[platform];
  if (found === undefined) return { ...draft, batch };
  batch.results[platform] =
    found && record?.postId
      ? { state: "sent", detail: record.postId }
      : reviewed(found);
  const resolved = afterPublish({ ...draft, batch }, batch.results);
  if (!draft.audienceEdited) return resolved;
  const selected = found
    ? draft.selected.filter((p) => p !== platform)
    : draft.selected;
  if (!resolved.batch && !selected.length) return resolved;
  return { ...draft, selected, batch: resolved.batch };
}
