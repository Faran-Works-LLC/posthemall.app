import { version } from "../package.json";
import foldLogo from "../graphics/web/fold.png?inline";
import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke, Channel } from "@tauri-apps/api/core";
import {
  Circle,
  History as HistoryIcon,
  Info,
  CheckCircle2,
  Image as ImageIcon,
  Link2,
  PenSquare,
  Send,
  UserRoundPlus,
  Users,
  X,
  ChevronRight,
  ChevronLeft,
  Plus,
} from "lucide-react";
import { Badge, Logo, Preview } from "./Artwork";
import {
  Accounts,
  AddBrand,
  DeliveryPanel,
  Brands,
  ImageUrl,
  ResultsPanel,
  Modal,
  Warning,
} from "./Dialogs";
import {
  afterPublish,
  identity,
  operationId,
  maxBytes,
  editDraft,
  reviewed,
  type History,
  type Report,
  type Keys,
  failed,
  fresh,
  issue,
  lengthOf,
  limits,
  message,
  payload,
  platforms,
  readPhoto,
  toggled,
  type Draft,
  type Library,
  type Platform,
  type Results,
  type Outcome,
} from "./model";
import "./style.css";
import { PostHistory, type Replay } from "./PostHistory";

type Panel =
  | "addBrand"
  | "history"
  | "posts"
  | "brands"
  | "image"
  | "accounts"
  | "results"
  | "notice";
function BrandSwitcher({
  library,
  busy,
  switchBrand,
  add,
}: {
  library: Library;
  busy: boolean;
  switchBrand: (id: string) => void;
  add: () => void;
}) {
  const rail = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ left: false, right: false });
  function measure() {
    const el = rail.current;
    if (!el) return;
    const left = el.scrollLeft > 1;
    const right = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
    setEdges((prev) =>
      prev.left === left && prev.right === right ? prev : { left, right },
    );
  }
  useEffect(() => {
    const el = rail.current!;
    const reveal = () => {
      // Fit whole cards between the arrows, even in a narrow window.
      const gap = parseFloat(getComputedStyle(el).columnGap);
      const visible = Math.max(
        1,
        Math.floor((el.clientWidth + gap) / (188 + gap)),
      );
      const cardWidth = Math.floor((el.clientWidth + gap) / visible - gap);
      el.style.setProperty("--card-width", cardWidth + "px");
      el.querySelector('[aria-pressed="true"]')?.scrollIntoView({
        inline: "nearest",
        block: "nearest",
      });
      measure();
    };
    const observer = new ResizeObserver(reveal);
    observer.observe(el);
    reveal();
    return () => observer.disconnect();
  }, [library.active, library.brands.length]);
  function page(direction: number) {
    const el = rail.current!;
    el.scrollBy({
      left: direction * el.clientWidth * 0.85,
      behavior: "smooth",
    });
  }
  const overflow = edges.left || edges.right;
  return (
    <div className="brand-switcher" role="group" aria-label="Brands">
      {overflow && (
        <button
          className="icon"
          aria-label="Previous brands"
          disabled={!edges.left}
          onClick={() => page(-1)}
        >
          <ChevronLeft />
        </button>
      )}
      <div className="brands" ref={rail} onScroll={measure}>
        {library.brands.map((b, i) => (
          <button
            key={b.id}
            title={b.name}
            aria-pressed={library.active === b.id}
            disabled={busy}
            onClick={() => switchBrand(b.id)}
          >
            <Badge name={b.name} i={i} />
            <div>
              <b>{b.name}</b>
              <small>
                {library.repair.includes(i)
                  ? "Repair required"
                  : Object.keys(b.profiles).length +
                    " of " +
                    platforms.length +
                    " connected"}
              </small>
            </div>
            {library.active === b.id && <CheckCircle2 className="check" />}
          </button>
        ))}
      </div>

      {overflow && (
        <button
          className="icon"
          aria-label="Next brands"
          disabled={!edges.right}
          onClick={() => page(1)}
        >
          <ChevronRight />
        </button>
      )}
      <button className="add-brand" disabled={busy} onClick={add}>
        <Plus />
        Add brand
      </button>
    </div>
  );
}

function Wordmark({ disabled = false }: { disabled?: boolean }) {
  const [about, setAbout] = useState(false);
  const close = () => setAbout(false);
  return (
    <div className="app-identity">
      <div className="wordmark">
        <img src={foldLogo} width="46" height="46" alt="" />
        Post Them all
      </div>
      <button
        className="icon"
        disabled={disabled}
        title="About Post Them all"
        aria-label="About Post Them all"
        onClick={() => setAbout(true)}
      >
        <Info />
      </button>
      {about && (
        <Modal label="About Post Them all" close={close}>
          <div className="about-app">
            <img src={foldLogo} width="72" height="72" alt="" />
            <h2>Post Them all</h2>
            <p>Version {version}</p>
            <p>Faran Works LLC</p>
            <small>Support</small>
            <strong>support@faran.works</strong>
            <button className="primary" onClick={close}>
              Close
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}

function App() {
  const [lib, setLib] = useState<Library>();
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [panel, show] = useState<Panel>();
  const [initial, focusAccount] = useState<Platform>();
  const [error, warn] = useState("");
  const [busy, wait] = useState(false);
  const [results, update] = useState<Results>({});
  const [history, setHistory] = useState<History>();
  const [keys, setKeys] = useState<Keys>({});
  const [replay, setReplay] = useState<Replay>();
  const [postId, track] = useState<string>();
  const file = useRef<HTMLInputElement>(null);
  const sequence = useRef(0);
  const [operation, setOperation] = useState("");
  const [reset, confirmReset] = useState(false);
  function load() {
    warn("");
    Promise.all([invoke<Library>("library"), invoke<History>("history")])
      .then(([data, log]) => {
        setHistory(log);
        setLib(data);
        if (data.notice) show("notice");
      })
      .catch((e) => warn(message(e)));
  }
  useEffect(load, []);
  async function recover(backup?: boolean) {
    wait(true);
    try {
      await invoke("retry_startup", { backup });
      load();
    } catch (e) {
      warn(message(e));
    } finally {
      wait(false);
    }
  }
  if (!lib || !history)
    return (
      <main className="startup">
        <Wordmark />
        {error ? (
          <div className="stack">
            <Warning value={error} />
            <p>
              Publishing is paused. Check the saved files before restoring. A
              restore preserves both copies and clears the selected brand.
            </p>
            <button
              className="primary"
              disabled={busy}
              onClick={() => recover()}
            >
              Retry opening
            </button>
            <button
              className="outline"
              disabled={busy}
              onClick={() =>
                invoke("open_storage").catch((e) => warn(message(e)))
              }
            >
              Open data folder
            </button>
            <button
              className="outline"
              disabled={busy}
              onClick={() => recover(false)}
            >
              Restore primary brand snapshot
            </button>
            <button
              className="outline"
              disabled={busy}
              onClick={() => recover(true)}
            >
              Restore backup brand snapshot
            </button>
          </div>
        ) : (
          <p>Opening your brands…</p>
        )}
      </main>
    );
  const library = lib;
  const id = library.active;
  function saveBrands(next: Library) {
    setLib(next);
    warn("");
    show(
      next.notice && next.notice !== library.notice && next.active
        ? "notice"
        : undefined,
    );
  }
  function brandDeleted(next: Library, removed: string) {
    setDrafts((prev) => {
      const copy = { ...prev };
      delete copy[removed];
      return copy;
    });
    confirmReset(false);
    setKeys({});
    update({});
    focusAccount(undefined);
    saveBrands(next);
  }
  const brandDialog =
    panel === "addBrand" ? (
      <AddBrand save={saveBrands} close={close} />
    ) : panel === "brands" ? (
      <Brands
        library={library}
        history={history}
        save={saveBrands}
        deleted={brandDeleted}
        close={close}
      />
    ) : null;
  if (!library.brands.length)
    return (
      <main className="startup">
        <Wordmark />
        <div className="stack">
          <h2>Add your first brand</h2>
          <p>
            Create a brand to connect your social accounts and start a post.
          </p>
          <button className="primary" onClick={() => show("addBrand")}>
            Add brand
          </button>
          <Warning value={library.cleanup || error} />
        </div>
        {brandDialog}
      </main>
    );
  const brand = library.brands.find((b) => b.id === id)!;
  if (!brand || library.repair.includes(library.brands.indexOf(brand)))
    return (
      <main className="startup">
        <Wordmark />
        <div className="stack">
          <h2>{brand ? "Repair " + brand.name : "Choose a brand"}</h2>
          <p>
            {brand
              ? "This slot could not be recovered safely. Restore a trusted snapshot in the data folder and restart, or start with an empty slot. The archived files will be kept."
              : "Choose the brand you intend to post to."}
          </p>
          {library.brands.map((b, i) => (
            <button
              key={b.id}
              className="outline"
              disabled={busy || b.id === id}
              onClick={() => {
                confirmReset(false);
                void switchBrand(b.id);
              }}
            >
              {b.name}
              {library.repair.includes(i) ? " · Repair required" : ""}
            </button>
          ))}
          {brand && (
            <>
              <button
                className="outline"
                onClick={() =>
                  invoke("open_storage").catch((e) => warn(message(e)))
                }
              >
                Open data folder
              </button>
              <button
                className="danger-link"
                disabled={busy}
                onClick={async () => {
                  if (!reset) return confirmReset(true);
                  wait(true);
                  try {
                    setLib(await invoke<Library>("reset_slot", { id }));
                    confirmReset(false);
                    show(undefined);
                  } catch (e) {
                    warn(message(e));
                  } finally {
                    wait(false);
                  }
                }}
              >
                {reset ? "Confirm empty slot" : "Reset this slot"}
              </button>
            </>
          )}
          <button
            className="text-button"
            disabled={busy}
            onClick={() => show("brands")}
          >
            Manage brands
          </button>
          {library.cleanup && <Warning value={library.cleanup} />}
          <Warning value={error} />
        </div>
        {brandDialog}
      </main>
    );
  const shared = library.shared[id] ?? [];
  const draft = drafts[id] ?? fresh();
  const conflicts = library.conflicts[id] ?? [];
  const conflict = draft.selected.find((p) => conflicts.includes(p));
  const records = Object.entries(history.records)
    .filter(([, r]) => r.brand === id)
    .sort((a, b) => b[1].started - a[1].started);
  const { text, selected, photo } = draft;
  function change(patch: Partial<Draft>) {
    if (busy) return;
    setDrafts((prev) => ({
      ...prev,
      [id]: editDraft(prev[id] ?? fresh(), patch),
    }));
  }
  function close() {
    show(undefined);
    warn("");
  }
  function manage(p?: Platform) {
    focusAccount(p);
    show("accounts");
  }
  const missing = selected.filter((p) => !brand.profiles[p]);
  const shortest = platforms
    .filter((p) => selected.includes(p))
    .sort((a, b) => limits[a] - limits[b])[0];
  const count = shortest ? lengthOf(shortest, text) : Array.from(text).length;
  const problem = issue(draft);
  const ready =
    !history.blocked &&
    !selected.some((p) => shared.includes(p)) &&
    !conflict &&
    !!selected.length &&
    !missing.length &&
    !problem &&
    (!!text.trim() || !!photo);
  async function switchBrand(next: string) {
    if (busy || id === next) return;
    wait(true);
    warn("");
    try {
      await invoke("select_brand", { id: next });
      setLib({ ...library, active: next });
    } catch (e) {
      warn(message(e));
    } finally {
      wait(false);
    }
  }
  async function attach(image: File) {
    warn("");
    wait(true);
    try {
      if (image.size > maxBytes) throw Error("Choose an image up to 5 MB.");
      const data = await new Promise<string>((ok, fail) => {
        const reader = new FileReader();
        reader.onload = () => ok(String(reader.result));
        reader.onerror = () => fail(Error("Cannot read that file."));
        reader.readAsDataURL(image);
      });
      change({ photo: await readPhoto(data, image.name) });
    } catch (e) {
      warn(message(e));
    } finally {
      wait(false);
    }
  }
  async function publish(retrying: boolean, past?: Replay) {
    if (busy || (!past && !retrying && !ready)) return;
    const archived = retrying ? replay : past;
    let source = archived?.draft ?? draft;
    const targets = retrying ? failed(results) : source.selected;
    if (!targets.length) return;
    const retryPostId =
      archived?.id ??
      (retrying
        ? postId
        : targets.every((p) => draft.batch?.results[p]?.state === "failed")
          ? draft.batch?.postId
          : undefined);
    // Adding new destinations starts a new entry. Keep the older entry’s
    // failures in history so they cannot be retried against this new ID.
    if (
      !retrying &&
      !archived &&
      source.batch &&
      !retryPostId &&
      targets.some((p) => source.batch?.results[p]?.state !== "failed")
    ) {
      source = { ...source, batch: undefined };
      setDrafts((prev) => ({ ...prev, [id]: source }));
    }
    setReplay(archived);
    track(retryPostId);
    const run = ++sequence.current;
    const batchId = operationId();
    setOperation(batchId);
    const previous = retrying ? results : (source.batch?.results ?? {});
    const priorKeys = retrying ? keys : (source.batch?.keys ?? {});
    setKeys(priorKeys);
    const checking: Results = { ...previous };
    targets.forEach((p) => (checking[p] = { state: "checking" }));
    update(checking);
    wait(true);
    warn("");
    show("results");
    const observed: Results = {};
    const progress = new Channel<[Platform, Outcome]>();
    progress.onmessage = ([p, status]) => {
      if (sequence.current !== run) return;
      observed[p] = status;
      update((old) => ({ ...old, [p]: status }));
    };
    try {
      const response = await invoke<Report>("publish", {
        submission: {
          id,
          batchId,
          targets,
          draft: payload(source),
          retryPostId,
          expected: Object.fromEntries(
            targets.map((p) => [p, identity(brand.profiles[p])]),
          ),
        },
        progress,
      });
      track(response.postId ?? retryPostId);
      setHistory(response.history);
      setKeys({ ...priorKeys, ...response.keys });
      update({ ...previous, ...response.results });
    } catch (e) {
      const preflight =
        typeof e === "object" && e && "preflight" in e
          ? String(e.preflight)
          : null;
      warn(
        preflight ??
          "The final response was interrupted. Check Deliveries and the selected accounts before posting again.",
      );
      const rejected: Results = { ...previous };
      for (const p of targets) {
        if (previous[p]?.state === "sent" || previous[p]?.state === "unknown")
          continue;
        if (observed[p]?.state === "sent") rejected[p] = observed[p];
        else
          rejected[p] = preflight
            ? {
                state: "failed",
                detail: "Not sent · Check your account and draft.",
              }
            : { state: "held" };
      }
      if (!preflight) {
        try {
          let report: Report | null;
          do {
            report = await invoke<Report | null>("reconcile", { id, batchId });
            if (!report)
              await new Promise((resolve) => setTimeout(resolve, 350));
          } while (!report);
          track(report.postId ?? retryPostId);
          setHistory(report.history);
          setKeys({ ...priorKeys, ...report.keys });
          Object.assign(rejected, report.results);
          if (targets.every((p) => report.results[p])) warn("");
        } catch {
          /* Keep the last known receipts until the app reconnects. */
        }
      }
      update(rejected);
    } finally {
      sequence.current++;
      setOperation("");
      show("results");
      wait(false);
    }
  }
  async function resolve(platform: Platform, found: boolean) {
    wait(true);
    warn("");
    try {
      const key = keys[platform];
      if (!key) throw Error("Open Deliveries to review this post.");
      setHistory(await invoke<History>("review", { id, key, found }));
      update({ ...results, [platform]: reviewed(found) });
    } catch (e) {
      warn(message(e));
    } finally {
      wait(false);
    }
  }

  async function finish() {
    const linked = replay && draft.batch?.postId === replay.id;
    const source = replay && !linked ? replay.draft : draft;
    const next = afterPublish(source, results, keys, postId);
    if (!next.batch) {
      const receipts = { ...source.batch?.keys, ...keys };
      const confirmed = platforms.flatMap((p) =>
        receipts[p] && history?.records[receipts[p]]?.postId
          ? [receipts[p]]
          : [],
      );
      if (confirmed.length) {
        wait(true);
        try {
          setHistory(
            await invoke<History>("acknowledge", { id, keys: confirmed }),
          );
        } catch (e) {
          warn("Published. Receipt cleanup is pending. " + message(e));
        } finally {
          wait(false);
        }
      }
    }
    if (!replay || linked) {
      setDrafts((prev) => ({ ...prev, [id]: next }));
    }
    show(replay ? "posts" : undefined);
    setReplay(undefined);
    track(undefined);
  }

  // A review from the delivery list may refer to an earlier draft or session.
  function historyChanged(log: History, key?: string, recorded?: boolean) {
    setHistory(log);
    if (!key || !draft.batch) return;
    const p = platforms.find((p) => draft.batch?.keys[p] === key);
    if (!p) return;
    const batch = {
      postId: draft.batch.postId,
      keys: { ...draft.batch.keys },
      results: { ...draft.batch.results },
    };
    if (recorded !== undefined) batch.results[p] = reviewed(recorded);
    if (!log.records[key]) delete batch.keys[p];
    // Dismissing a receipt is bookkeeping. Only an explicit review can
    // change the outcome, and it must respect subsequent audience edits.
    let next: Draft = { ...draft, batch };
    if (recorded !== undefined) {
      const resolved = afterPublish(next, batch.results);
      if (!draft.audienceEdited || !resolved.batch) next = resolved;
      else if (recorded)
        next.selected = draft.selected.filter((item) => item !== p);
    }
    setDrafts((prev) => ({ ...prev, [id]: next }));
  }
  const all = selected.length === platforms.length;
  return (
    <>
      <header>
        <nav>
          {operation && (
            <button className="outline" onClick={() => show("results")}>
              Show progress
            </button>
          )}
          <Wordmark disabled={busy} />
          <button
            className="outline"
            disabled={busy}
            onClick={() => show("posts")}
          >
            <HistoryIcon />
            Post history
          </button>
          {(records.length > 0 || history.blocked || history.warning) && (
            <button
              className="outline"
              disabled={busy}
              onClick={() => show("history")}
            >
              Deliveries{records.length ? " (" + records.length + ")" : ""}
            </button>
          )}
          <button
            className="outline"
            disabled={busy}
            onClick={() => show("brands")}
          >
            <PenSquare />
            Manage brands
          </button>
          <button className="primary" disabled={busy} onClick={() => manage()}>
            <Users />
            Manage channels
          </button>
        </nav>
        <BrandSwitcher
          library={library}
          busy={busy}
          switchBrand={switchBrand}
          add={() => show("addBrand")}
        />
      </header>
      <main className="workspace">
        <section className="composer">
          <h1>Create post</h1>
          {Object.values(library.shared).some((list) => list.length > 0) && (
            <Warning value="Quit the Swift app and review its deliveries. Move each shared credential in Manage channels before posting. Once moved, only this app can use it." />
          )}
          {history.blocked && (
            <button
              disabled={busy}
              className="attention"
              onClick={() => show("history")}
            >
              Publishing paused · Review delivery history
            </button>
          )}
          {history.warning && <Warning value={history.warning} />}
          {library.cleanup && <Warning value={library.cleanup} />}
          <div className="row">
            <b title={brand.name}>Post to {brand.name}</b>
            <button
              className="text-button"
              disabled={busy}
              onClick={() => change({ selected: all ? [] : [...platforms] })}
            >
              {all ? "Deselect all" : "Select all"}
            </button>
          </div>
          <div className="destinations">
            {platforms.map((p) => {
              const profile = brand.profiles[p];
              const on = selected.includes(p);
              return (
                <button
                  key={p}
                  disabled={busy}
                  className="destination"
                  title={profile?.name ?? "Not connected"}
                  aria-label={p}
                  aria-pressed={on}
                  onClick={() => change(toggled(draft, p))}
                >
                  <div className="row">
                    <Logo p={p} />
                    {on ? (
                      <CheckCircle2 className="check" />
                    ) : (
                      <Circle size={17} color="#cdd5d1" />
                    )}
                  </div>
                  <b>{p}</b>
                  <small>
                    {conflicts.includes(p)
                      ? "Ownership conflict"
                      : profile?.handle
                        ? "@" + profile.handle
                        : (profile?.name ?? "Not connected")}
                  </small>
                </button>
              );
            })}
          </div>
          <div className="editor">
            <textarea
              key={id}
              disabled={busy}
              aria-label="Post text"
              placeholder="What’s on your mind?"
              value={text}
              onChange={(e) => change({ text: e.target.value })}
            />
            {photo && (
              <div className="attachment">
                <img src={photo.data} alt="Attachment" />
                <div>
                  <b>{photo.name}</b>
                  <small>{photo.remote ? "Image URL" : "Local file"}</small>
                </div>
                <button
                  className="icon"
                  disabled={busy}
                  aria-label="Remove image"
                  onClick={() => change({ photo: undefined })}
                >
                  <X />
                </button>
              </div>
            )}
            <div className="tools">
              <input
                ref={file}
                hidden
                type="file"
                accept="image/png,image/jpeg"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) void attach(f);
                  e.target.value = "";
                }}
              />
              <button
                disabled={busy}
                className="text-button"
                onClick={() => file.current?.click()}
              >
                <ImageIcon />
                Add image
              </button>
              <button
                disabled={busy}
                className="text-button"
                onClick={() => show("image")}
              >
                <Link2 />
                Image URL
              </button>
              <small
                title={shortest && shortest + " character limit"}
                className={
                  shortest && count > limits[shortest] ? "invalid" : ""
                }
              >
                {shortest
                  ? count + " / " + limits[shortest]
                  : count + " characters"}
              </small>
            </div>
          </div>
          {!panel && error && <Warning value={error} />}
          <div className="publish row">
            {conflict ? (
              <button
                disabled={busy}
                className="text-button"
                onClick={() => manage(conflict)}
              >
                Resolve {conflict} ownership
              </button>
            ) : selected.some((p) => shared.includes(p)) ? (
              <button
                className="text-button"
                disabled={busy}
                onClick={() => manage(selected.find((p) => shared.includes(p)))}
              >
                Move shared credential
              </button>
            ) : missing.length ? (
              <button
                className="text-button"
                disabled={busy}
                onClick={() =>
                  manage(missing.length === 1 ? missing[0] : undefined)
                }
              >
                <UserRoundPlus />
                Connect{" "}
                {missing.length === 1
                  ? missing[0]
                  : missing.length + " channels"}
                <ChevronRight size={14} />
              </button>
            ) : problem ? (
              <span className="invalid">{problem}</span>
            ) : (
              <span>
                {selected.length
                  ? brand.name +
                    " · " +
                    selected.length +
                    (selected.length === 1 ? " channel" : " channels")
                  : "Select a platform to publish"}
              </span>
            )}
            <button
              className="primary"
              disabled={busy || !ready}
              onClick={() => publish(false)}
            >
              <Send fill="white" />
              Publish now
            </button>
          </div>
        </section>
        <Preview
          brand={brand}
          draft={draft}
          onChange={(preview) => change({ preview })}
        />
      </main>
      {panel === "notice" && (
        <Modal label="Brand settings" close={close}>
          <h2>Brand settings</h2>
          <p>{library.notice}</p>
          <footer>
            <button className="primary" onClick={close}>
              Got it
            </button>
          </footer>
        </Modal>
      )}
      {panel === "accounts" && (
        <Accounts
          brand={brand}
          conflicts={conflicts}
          shared={shared}
          save={(next) => {
            const changed = platforms.filter(
              (p) =>
                identity(brand.profiles[p]) !==
                identity(next.brands.find((b) => b.id === id)?.profiles[p]),
            );
            if (
              changed.length &&
              (draft.audienceEdited || draft.text || draft.photo || draft.batch)
            ) {
              const selected = draft.selected.filter(
                (p) => !changed.includes(p),
              );
              const batch = draft.batch
                ? {
                    postId: draft.batch.postId,
                    keys: { ...draft.batch.keys },
                    results: { ...draft.batch.results },
                  }
                : undefined;
              if (batch)
                for (const p of changed) {
                  delete batch.keys[p];
                  delete batch.results[p];
                }
              change({
                selected,
                batch,
                preview: selected[0] ?? draft.preview,
              });
            }
            setLib(next);
          }}
          initial={initial}
          close={close}
        />
      )}
      {brandDialog}
      {panel === "image" && (
        <ImageUrl
          instagram={selected.includes("Instagram")}
          save={(photo) => change({ photo })}
          close={close}
        />
      )}
      {panel === "posts" && (
        <PostHistory
          brand={brand}
          occupied={!!(draft.text || draft.photo || draft.batch)}
          close={close}
          duplicate={(copy) => {
            setDrafts((prev) => ({ ...prev, [id]: copy }));
            close();
          }}
          retry={(past) => void publish(false, past)}
          deleted={(removed) => {
            if (draft.batch?.postId === removed)
              change({ batch: { ...draft.batch, postId: undefined } });
          }}
        />
      )}
      {panel === "history" && (
        <DeliveryPanel
          brand={brand}
          history={history}
          records={records}
          onChange={historyChanged}
          close={close}
        />
      )}
      {panel === "results" && (
        <ResultsPanel
          brand={brand}
          results={results}
          busy={busy}
          hide={() => show(undefined)}
          stop={
            operation
              ? () =>
                  invoke("cancel_operation", { operation })
                    .then(() =>
                      warn(
                        "Stopping unsent posts. Waiting for requests already sent.",
                      ),
                    )
                    .catch((e) => warn(message(e)))
              : undefined
          }
          fromHistory={!!replay}
          retry={() => publish(true)}
          error={error || history.warning || ""}
          finish={finish}
          resolve={resolve}
        />
      )}
    </>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
