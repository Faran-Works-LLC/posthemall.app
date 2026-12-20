import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  CheckCircle2,
  CircleAlert,
  LoaderCircle,
  PauseCircle,
} from "lucide-react";
import { Logo } from "./Artwork";
import {
  platforms,
  failed,
  matchedReceipt,
  message,
  type Brand,
  type History,
  type Delivery,
  type Platform,
  type Results,
} from "./model";

import { Modal, Close, Warning } from "./Dialogs";

export function ResultsPanel({
  fromHistory,
  hide,
  stop,
  brand,
  results,
  busy,
  retry,
  finish,
  resolve,
  error,
}: {
  brand: Brand;
  results: Results;
  busy: boolean;
  hide: () => void;
  stop?: () => void;
  fromHistory: boolean;
  retry: () => void;
  finish: () => void;
  resolve: (p: Platform, found: boolean) => Promise<void>;
  error: string;
}) {
  const [review, choose] = useState<Platform>();
  const list = Object.values(results);
  const matched = matchedReceipt(results);
  const checking = list.some((r) => r.state === "checking"),
    uncertain = list.some((r) => r.state === "unknown"),
    complete = list.length > 0 && list.every((r) => r.state === "sent");
  const title = busy
    ? checking
      ? "Checking accounts…"
      : "Publishing…"
    : matched
      ? "Nothing new was sent"
      : uncertain
        ? "Check delivery"
        : complete
          ? "Post published"
          : "Publishing results";
  return (
    <Modal label="Publishing results" close={stop ? hide : undefined}>
      {stop && (
        <div className="row">
          <button className="text-button" onClick={hide}>
            Hide
          </button>
          <button className="outline" onClick={stop}>
            Stop unsent posts
          </button>
        </div>
      )}
      <small className="eyebrow">{brand.name}</small>
      <h2>{title}</h2>
      <Warning value={error} />
      {review ? (
        <>
          <p>
            Check {brand.profiles[review]?.name} on {review}. A delayed post
            could appear twice if you retry. Confirming a missing post enables
            retry without sending anything yet.
          </p>
          <div className="stack">
            <button
              disabled={busy}
              className="primary"
              onClick={async () => {
                await resolve(review, true);
                choose(undefined);
              }}
            >
              I found the post
            </button>
            <button
              disabled={busy}
              className="outline"
              onClick={async () => {
                await resolve(review, false);
                choose(undefined);
              }}
            >
              I checked and it’s missing
            </button>
            <button disabled={busy} onClick={() => choose(undefined)}>
              Cancel
            </button>
          </div>
        </>
      ) : (
        <>
          {platforms.map((p) => {
            const result = results[p];
            if (!result) return null;
            const { state, detail } = result;
            const labels = {
              checking: "Checking credentials…",
              sending: "Sending final request…",
              preparing:
                p === "Instagram"
                  ? "Processing image · Up to 5 minutes"
                  : "Preparing post…",
              failed: detail,
              unknown: "Delivery uncertain · Retry paused",
              sent: "Published · " + detail,
              priorSent: `Already published · ${detail}. Dismiss the earlier receipt in Deliveries before posting again.`,
              priorUnknown:
                "An earlier delivery is uncertain. Check this account and review the receipt in Deliveries.",
              matchedSent: `Already published. Switch to “${detail}” and open Deliveries to see the receipt.`,
              matchedUnknown: `Delivery uncertain. Switch to “${detail}” and open Deliveries to review before retrying.`,
              held: "Skipped · Check before selecting again.",
            };
            return (
              <div className={"result " + state} key={p}>
                <Logo p={p} />
                <div>
                  <b>
                    {p} · {brand.profiles[p]?.name}
                  </b>
                  <small>{labels[state]}</small>
                </div>
                {state === "unknown" ? (
                  <button
                    className="outline"
                    disabled={busy}
                    onClick={() => choose(p)}
                  >
                    Review
                  </button>
                ) : state === "sent" ? (
                  <CheckCircle2 />
                ) : state === "failed" ? (
                  <CircleAlert />
                ) : state === "held" ||
                  state === "priorSent" ||
                  state === "priorUnknown" ||
                  state === "matchedSent" ||
                  state === "matchedUnknown" ? (
                  <PauseCircle />
                ) : (
                  <LoaderCircle className="spin" />
                )}
              </div>
            );
          })}
          {uncertain && (
            <p>
              Retry skips uncertain accounts until you confirm the post is
              missing.
            </p>
          )}
          {!busy && (
            <footer>
              <button
                onClick={finish}
                className={complete ? "primary" : "outline"}
              >
                {fromHistory
                  ? "Back to history"
                  : complete
                    ? "Done"
                    : "Back to draft"}
              </button>
              {!matched && failed(results).length > 0 && (
                <button className="primary" onClick={retry}>
                  Retry failed
                </button>
              )}
            </footer>
          )}
        </>
      )}
    </Modal>
  );
}

export function DeliveryPanel({
  brand,
  history,
  records,
  onChange,
  close,
}: {
  brand: Brand;
  history: History;
  records: [string, Delivery][];
  onChange: (status: History, key?: string, found?: boolean) => void;
  close: () => void;
}) {
  const [busy, wait] = useState(false);
  const [error, warn] = useState("");
  const [checked, confirm] = useState(false);
  const [chosen, choose] = useState<string>();
  async function act(key?: string, found?: boolean) {
    wait(true);
    warn("");
    try {
      const id = brand.id;
      const status =
        key === undefined
          ? await invoke<History>("restore_history")
          : found === undefined
            ? await invoke<History>("acknowledge", { id, keys: [key] })
            : await invoke<History>("review", { id, key, found });
      onChange(status, key, found);
      choose(undefined);
      if (!key && !Object.values(status.records).some((r) => r.brand === id))
        close();
    } catch (e) {
      warn(message(e));
      // RC-03. The review may have recovered a confirmation from history.
      if (key && found !== undefined) {
        const latest = await invoke<History>("history").catch(() => null);
        if (latest?.records[key]?.postId) {
          onChange(latest, key, true);
          choose(undefined);
        }
      }
    } finally {
      wait(false);
    }
  }
  return (
    <Modal label="Deliveries" close={busy ? undefined : close}>
      <div className="row">
        <div>
          <small>{history.blocked ? "All brands" : brand.name}</small>
          <h2>Deliveries</h2>
        </div>
        {!busy && <Close close={close} />}
      </div>
      <Warning value={error || history.warning || ""} />
      {history.blocked ? (
        <>
          <p>
            Delivery history is missing or damaged. Publishing is paused for all
            brands to prevent duplicates. Restore a saved copy of pending.json
            and reopen the app, or check recent posts on every connected account
            before continuing.
          </p>
          <label className="confirm-check">
            <input
              type="checkbox"
              disabled={busy}
              checked={checked}
              onChange={(e) => confirm(e.target.checked)}
            />
            I checked all accounts for recent posts. I’ll review any uncertain
            deliveries recovered from local history. Posts missing from both
            records cannot be checked for duplicates.
          </label>
          <footer>
            <button
              disabled={!checked || busy}
              className="primary"
              onClick={() => act()}
            >
              Resume publishing
            </button>
          </footer>
        </>
      ) : (
        <>
          <p>
            Check uncertain posts on the platform before retrying. Dismissing a
            published receipt allows a future post with the same content.
          </p>
          {!records.length && <p>No outstanding deliveries for this brand.</p>}
          {records.map(([key, r]) => (
            <section className="receipt" key={key}>
              <div className="result">
                <Logo p={r.platform} />
                <div>
                  <b>
                    {r.platform} · {r.account}
                  </b>
                  <small>
                    {r.started
                      ? new Date(r.started * 1000).toLocaleString()
                      : "Imported delivery"}
                  </small>
                  <small>
                    {r.postId
                      ? "Published · " + r.postId
                      : "Delivery uncertain"}
                  </small>
                </div>
                {r.postId ? (
                  <button
                    className="outline"
                    disabled={busy}
                    onClick={() => act(key)}
                  >
                    Dismiss
                  </button>
                ) : (
                  <button
                    className="outline"
                    disabled={busy}
                    onClick={() => choose(chosen === key ? undefined : key)}
                  >
                    Review
                  </button>
                )}
              </div>
              {chosen === key && !r.postId && (
                <div className="stack">
                  <button
                    className="primary"
                    disabled={busy}
                    onClick={() => act(key, true)}
                  >
                    I found the post
                  </button>
                  <button
                    className="outline"
                    disabled={busy}
                    onClick={() => act(key, false)}
                  >
                    I checked and it’s missing
                  </button>
                </div>
              )}
            </section>
          ))}
        </>
      )}
    </Modal>
  );
}
