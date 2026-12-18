import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowLeft,
  CheckCircle2,
  CircleAlert,
  ExternalLink,
  LoaderCircle,
  LockKeyhole,
  PauseCircle,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import { Logo, Badge } from "./Artwork";
import {
  platforms,
  identity,
  operationId,
  type Profile,
  failed,
  readPhoto,
  message,
  type Brand,
  type History,
  type Delivery,
  type Library,
  type Platform,
  type Photo,
  type Results,
} from "./model";

export function Modal({
  children,
  close,
  label,
}: {
  children: ReactNode;
  close?: () => void;
  label: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-label={label}
      onCancel={(e) => {
        e.preventDefault();
        close?.();
      }}
    >
      {children}
    </dialog>
  );
}
function Close({ close }: { close: () => void }) {
  return (
    <button className="icon" aria-label="Close" onClick={close}>
      <X size={19} />
    </button>
  );
}
export function Warning({ value }: { value: string }) {
  return value ? (
    <div className="error" role="alert">
      {value}
    </div>
  ) : null;
}

export function AddBrand({
  save,
  close,
}: {
  save: (lib: Library) => void;
  close: () => void;
}) {
  const [name, setName] = useState("");
  const [busy, wait] = useState(false);
  const [error, warn] = useState("");
  return (
    <Modal label="Add brand" close={busy ? undefined : close}>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          if (busy || !name.trim()) return;
          wait(true);
          try {
            save(await invoke<Library>("add_brand", { name: name.trim() }));
          } catch (err) {
            warn(message(err));
            wait(false);
          }
        }}
      >
        <h2>Add brand</h2>
        <p>
          Your new brand opens with a blank draft. Connect its accounts in
          Manage channels.
        </p>
        <label>
          Brand name
          <input
            required
            autoFocus

            disabled={busy}
            value={name}
            placeholder="Enter a unique name"
            onChange={(e) => {
              setName(e.target.value);
              warn("");
            }}
          />
        </label>
        <Warning value={error} />
        <footer>
          <button
            className="outline"
            type="button"
            disabled={busy}
            onClick={close}
          >
            Cancel
          </button>
          <button className="primary" disabled={busy || !name.trim()}>
            Create brand
          </button>
        </footer>
      </form>
    </Modal>
  );
}

export function Brands({
  library,
  history,
  save,
  deleted,
  close,
}: {
  library: Library;
  history: History;
  save: (lib: Library) => void;
  deleted: (lib: Library, id: string) => void;
  close: () => void;
}) {
  const { brands, revision } = library;
  const [names, set] = useState(brands.map((b) => b.name));
  const [removing, choose] = useState<Brand>();
  const [adding, add] = useState(false);
  const [error, warn] = useState("");
  const [busy, wait] = useState(false);
  const dirty = brands.some((b, i) => names[i] !== b.name);
  if (adding) return <AddBrand save={save} close={() => add(false)} />;
  if (removing) {
    const target = removing;
    const connected = platforms.filter((p) => target.profiles[p]);
    function cancel() {
      warn("");
      choose(undefined);
    }
    return (
      <Modal
        key="confirm"
        label="Delete brand"
        close={busy ? undefined : cancel}
      >
        <h2 className="delete-title">Delete “{target.name}”?</h2>
        <p>
          This permanently removes the brand, its draft, saved post history and
          images, all channel connections and their saved credentials from Post
          Them all.
        </p>
        {connected.length > 0 && (
          <div className="delete-channels">
            {connected.map((p) => {
              const profile = target.profiles[p]!;
              return (
                <div key={p}>
                  <Logo p={p} size={22} />
                  <div>
                    <b>{p}</b>
                    <small>
                      {profile.name} {profile.handle && "@" + profile.handle} (
                      {profile.id})
                    </small>
                  </div>
                </div>
              );
            })}
          </div>
        )}
        {library.shared[target.id]?.length > 0 && (
          <Warning value="This also removes shared credentials used by the Swift app. Quit Swift before continuing." />
        )}
        {Object.values(history.records).some((r) => r.brand === target.id) && (
          <Warning value="This brand has outstanding delivery records. Review them first if needed. Post Them all keeps receipts for duplicate checks." />
        )}
        <p>
          Your social accounts and published posts will stay online. You can’t
          undo this action.
        </p>
        <Warning value={error} />
        <footer>
          <button
            className="outline"
            disabled={busy}
            autoFocus
            onClick={cancel}
          >
            Cancel
          </button>
          <button
            className="primary danger"
            disabled={busy}
            onClick={async () => {
              if (busy) return;
              wait(true);
              try {
                const next = await invoke<Library>("delete_brand", {
                  id: target.id,
                  revision,
                  confirmed: true,
                });
                deleted(next, target.id);
              } catch (e) {
                warn(message(e));
                wait(false);
              }
            }}
          >
            {busy ? "Deleting…" : "Delete brand"}
          </button>
        </footer>
      </Modal>
    );
  }
  return (
    <Modal key="manage" label="Manage brands" close={busy ? undefined : close}>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          if (busy || !dirty) return;
          wait(true);
          try {
            save(await invoke<Library>("rename_brands", { names, revision }));
          } catch (err) {
            warn(message(err));
            wait(false);
          }
        }}
      >
        <div className="row">
          <h2>Manage brands</h2>
          <button
            className="outline"
            type="button"
            disabled={busy || dirty}
            onClick={() => add(true)}
          >
            <Plus />
            Add brand
          </button>
        </div>
        <p>
          {dirty
            ? "Save your changes before adding or deleting a brand."
            : "Edit a name to rename a brand. Its accounts and draft stay together."}
        </p>
        <div className="brand-names">
          {brands.map((b, i) => (
            <div className="brand-input" key={b.id}>
              <Badge name={names[i]} i={i} />
              <input
                required
                aria-label={"Brand " + (i + 1) + " name"}
                disabled={busy}

                value={names[i]}
                onChange={(e) => {
                  warn("");
                  set(names.map((n, j) => (i === j ? e.target.value : n)));
                }}
              />
              {platforms.map((p) => (
                <span
                  key={p}
                  title={p + " · " + (b.profiles[p]?.name ?? "Not connected")}
                  className={b.profiles[p] ? "" : "muted-icon"}
                >
                  <Logo p={p} size={20} />
                </span>
              ))}
              <button
                className="icon danger-link"
                title={"Delete " + b.name}
                aria-label={"Delete " + b.name}
                type="button"
                disabled={busy || dirty}
                onClick={() => {
                  warn("");
                  choose(b);
                }}
              >
                <Trash2 />
              </button>
            </div>
          ))}
        </div>
        <Warning value={error} />
        <footer>
          <button
            disabled={busy}
            type="button"
            className="outline"
            onClick={close}
          >
            {dirty ? "Cancel" : "Close"}
          </button>
          <button className="primary" disabled={busy || !dirty}>
            Save brands
          </button>
        </footer>
      </form>
    </Modal>
  );
}

const kinds = {
  X: "X profile",
  Facebook: "Facebook Page",
  Instagram: "Business or Creator",
  LinkedIn: "Company Page or personal profile",
};
const help = {
  X: "Use a user token with tweet.read, users.read, tweet.write and media. An app-only bearer token cannot publish.",
  Facebook:
    "Use a Page token with pages_manage_posts and pages_read_engagement. Personal profiles cannot publish through this API.",
  Instagram:
    "Use an Instagram Login token with instagram_business_basic and instagram_business_content_publish for a professional account.",
  LinkedIn:
    "Enable Share on LinkedIn and Sign In with LinkedIn using OpenID Connect. Use openid, profile and w_member_social.",
};

type AccountProps = {
  shared: Platform[];
  conflicts: Platform[];
  brand: Brand;
  initial?: Platform;
  save: (lib: Library) => void;
  close: () => void;
};
export function Accounts(props: AccountProps) {
  const { brand, initial, close } = props;
  const [p, choose] = useState(initial);
  const [busy, wait] = useState(false);
  return (
    <Modal label="Manage channels" close={busy ? undefined : close}>
      <div className="row">
        <div className="title">
          {p && (
            <button
              className="icon"
              disabled={busy}
              aria-label="All channels"
              onClick={() => choose(undefined)}
            >
              <ArrowLeft size={20} />
            </button>
          )}
          <div>
            <small>{brand.name}</small>
            <h2>{p ?? "Manage channels"}</h2>
          </div>
        </div>
        {!busy && <Close close={close} />}
      </div>
      {props.conflicts.length > 0 && (!p || props.conflicts.includes(p)) && (
        <Warning value="This account appears under multiple brands. Disconnect it from every brand except the one that should own it. Other channels remain available." />
      )}
      {!p ? (
        platforms.map((x) => (
          <button key={x} className="account" onClick={() => choose(x)}>
            <Logo p={x} size={32} />
            <div>
              <b>{x}</b>
              <small>{brand.profiles[x]?.name ?? kinds[x]}</small>
            </div>
            <span>
              {props.conflicts.includes(x)
                ? "Ownership conflict"
                : brand.profiles[x]
                  ? "Manage"
                  : "Connect"}
            </span>
          </button>
        ))
      ) : (
        <Connection
          {...props}
          p={p}
          back={() => choose(undefined)}
          busy={busy}
          wait={wait}
        />
      )}
      <small className="lock">
        <LockKeyhole size={14} /> Tokens stay in your system credential store.
      </small>
    </Modal>
  );
}

function Connection({
  brand,
  shared,
  p,
  save,
  back,
  busy,
  wait,
}: AccountProps & {
  p: Platform;
  back: () => void;
  busy: boolean;
  wait: (v: boolean) => void;
}) {
  const profile = brand.profiles[p];
  const [company, org] = useState(
    p === "LinkedIn" && profile?.organization !== false,
  );
  const [browser, method] = useState(false);
  const [error, warn] = useState("");
  const [remove, confirm] = useState(false);
  const [signing, sign] = useState(false);
  const [verified, setVerified] = useState<{
    ticket: string;
    profile: Profile;
  }>();
  const operation = useRef("");
  const accepted = useRef(false);
  useEffect(
    () => () => {
      if (verified && !accepted.current)
        void invoke("confirm_connection", {
          ticket: verified.ticket,
          accept: false,
        }).catch(() => {});
    },
    [verified],
  );
  const args = { id: brand.id, platform: p, expected: identity(profile) };
  async function send(form: HTMLFormElement, retry = false, transfer = false) {
    wait(true);
    warn("");
    sign(!remove);
    const data = new FormData(form);
    const field = (key: string) => String(data.get(key) ?? "").trim();
    try {
      const login = {
        retry,
        browser,
        token: field("token"),
        clientId: field("client"),
        refresh: field("refresh"),
        organization: company ? field("page") : null,
      };
      if (remove || transfer) {
        save(await invoke<Library>("disconnect", { ...args, transfer }));
        back();
      } else {
        operation.current = operationId();
        setVerified(
          await invoke("connect", {
            ...args,
            login,
            operation: operation.current,
          }),
        );
      }
    } catch (err) {
      warn(message(err));
    } finally {
      wait(false);
      sign(false);
    }
  }
  if (verified)
    return (
      <div className="stack">
        <h3>Confirm {p} account</h3>
        <p>
          Connect <b>{verified.profile.name}</b>{" "}
          {verified.profile.handle && "@" + verified.profile.handle} (
          {identity(verified.profile)}) to <b>{brand.name}</b>?
        </p>
        {profile && (
          <p>
            This will replace {profile.name} ({identity(profile)}).{" "}
            {shared.includes(p) &&
              "Quit Swift first. Its stored credential will be removed."}
          </p>
        )}
        <p>
          If the destination changes, select {p} again on any current draft.
        </p>
        <Warning value={error} />
        <footer>
          <button
            disabled={busy}
            className="outline"
            onClick={() => setVerified(undefined)}
          >
            Cancel
          </button>
          <button
            disabled={busy}
            className="primary"
            onClick={async () => {
              wait(true);
              try {
                save(
                  await invoke<Library>("confirm_connection", {
                    ticket: verified.ticket,
                    accept: true,
                  }),
                );
                accepted.current = true;
                back();
              } catch (e) {
                warn(message(e));
              } finally {
                wait(false);
              }
            }}
          >
            Confirm account
          </button>
        </footer>
      </div>
    );
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void send(e.currentTarget);
      }}
      autoComplete="off"
    >
      {shared.includes(p) && (
        <>
          <Warning value="Quit Swift and check for outstanding posts before moving or removing this credential. Swift will lose access." />
          {!remove && (
            <button
              type="button"
              className="outline"
              disabled={busy}
              onClick={(e) => send(e.currentTarget.form!, false, true)}
            >
              Move credential to this app
            </button>
          )}
        </>
      )}
      {profile && (
        <div className="connected">
          <Logo p={p} />
          <b>{profile.name}</b>
          {!remove && (
            <button
              type="button"
              disabled={busy}
              className="danger-link"
              onClick={() => {
                confirm(true);
                warn("");
              }}
            >
              Disconnect
            </button>
          )}
        </div>
      )}
      {remove ? (
        <p>
          Remove this channel’s token from the system credential store? You can
          revoke access separately on the platform.
        </p>
      ) : (
        <>
          {p === "LinkedIn" && (
            <div className="segmented">
              {["Company Page", "Personal profile"].map((label, i) => (
                <button
                  type="button"
                  key={label}
                  disabled={busy}
                  aria-pressed={company === (i === 0)}
                  onClick={() => {
                    org(!i);
                    method(false);
                    warn("");
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
          )}
          {(p === "X" || (p === "LinkedIn" && !company)) && (
            <div className="segmented">
              {["Access token", "Browser sign-in"].map((label, i) => (
                <button
                  type="button"
                  disabled={busy}
                  key={label}
                  aria-pressed={browser === !!i}
                  onClick={() => {
                    method(!!i);
                    warn("");
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
          )}
          <div key={String(company) + browser}>
            <p className="instructions">
              {company
                ? "Use a Page admin token with rw_organization_admin and w_organization_social."
                : browser
                  ? p === "X"
                    ? "Enable OAuth 2.0 for a public native app. Register this exact callback URL."
                    : "LinkedIn must enable native PKCE for your app. Enable Share on LinkedIn and OpenID Connect."
                  : help[p]}
            </p>
            {browser && p === "X" && (
              <code>http://127.0.0.1:48761/callback</code>
            )}
            <button
              type="button"
              className="text-button"
              onClick={() =>
                invoke("developer_tools", { platform: p, browser }).catch((e) =>
                  warn(message(e)),
                )
              }
            >
              <ExternalLink />
              Open developer tools
            </button>
            {company && (
              <label>
                Organization ID
                <input
                  name="page"
                  required
                  pattern="[0-9]+"
                  defaultValue={profile?.organization ? profile.id : ""}
                  disabled={busy}
                  placeholder="Numeric LinkedIn Page ID"
                />
              </label>
            )}
            {browser ? (
              <label>
                Client ID
                <input
                  name="client"
                  required
                  disabled={busy}
                  placeholder="Public OAuth 2.0 client ID"
                />
              </label>
            ) : (
              <>
                <label>
                  {p === "Facebook" ? "Page access token" : "User access token"}
                  <input
                    type="password"
                    name="token"
                    required
                    autoComplete="new-password"
                    disabled={busy}
                    placeholder="Paste access token"
                  />
                </label>
                {p === "X" && (
                  <>
                    <label>
                      Automatic renewal (optional)
                      <input
                        name="client"
                        aria-label="X client ID"
                        disabled={busy}
                        placeholder="OAuth 2.0 client ID"
                      />
                    </label>
                    <input
                      name="refresh"
                      type="password"
                      aria-label="Refresh token"
                      autoComplete="new-password"
                      disabled={busy}
                      placeholder="Refresh token"
                    />
                    <small>
                      Enter both values from the same public app, or leave both
                      blank.
                    </small>
                    <button
                      type="button"
                      className="text-button"
                      disabled={busy}
                      onClick={(e) => send(e.currentTarget.form!, true)}
                    >
                      Retry saved X verification
                    </button>
                    <small>
                      Use this after X renewed a token but verification was
                      interrupted.
                    </small>
                  </>
                )}
              </>
            )}
          </div>
        </>
      )}
      <Warning value={error} />
      <footer>
        {remove && (
          <button
            type="button"
            className="outline"
            disabled={busy}
            onClick={() => confirm(false)}
          >
            Cancel
          </button>
        )}
        {busy && signing && browser && (
          <button
            type="button"
            className="outline"
            onClick={() =>
              invoke("cancel_operation", { operation: operation.current })
            }
          >
            Cancel
          </button>
        )}
        <button
          className={"primary " + (remove ? "danger" : "")}
          disabled={busy}
        >
          {busy ? (
            <>
              <LoaderCircle className="spin" />
              {browser ? "Waiting for sign-in…" : "Checking…"}
            </>
          ) : remove ? (
            "Disconnect"
          ) : browser ? (
            "Continue in browser"
          ) : (
            "Verify account"
          )}
        </button>
      </footer>
    </form>
  );
}

export function ImageUrl({
  save,
  close,
  instagram,
}: {
  instagram: boolean;
  save: (p: Photo) => void;
  close: () => void;
}) {
  const [busy, wait] = useState(false),
    [error, warn] = useState("");
  const cancelled = useRef(false);
  function cancel() {
    cancelled.current = true;
    close();
  }
  return (
    <Modal label="Image URL" close={cancel}>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const url = String(new FormData(e.currentTarget).get("url")).trim();
          wait(true);
          try {
            const data = await invoke<string>("fetch_image", {
              url,
              instagram,
            });
            const photo = await readPhoto(
              data,
              new URL(url).pathname.split("/").pop() || "Web image",
              url,
            );
            if (!cancelled.current) {
              save(photo);
              close();
            }
          } catch (err) {
            warn(message(err));
            wait(false);
          }
        }}
      >
        <h2>Add image URL</h2>
        <p>
          Use a direct public HTTPS link up to 5 MB. Instagram fetches a JPEG
          from this URL. We recheck the image before publishing. Keep it public
          and unchanged until Instagram finishes fetching it. Other channels
          receive the previewed copy.
        </p>
        <input
          disabled={busy}
          aria-label="Image URL"
          type="url"
          name="url"
          required
          placeholder="https://example.com/photo.jpg"
        />
        <Warning value={error} />
        <footer>
          <button type="button" className="outline" onClick={cancel}>
            Cancel
          </button>
          <button className="primary" disabled={busy}>
            {busy ? "Checking…" : "Add image"}
          </button>
        </footer>
      </form>
    </Modal>
  );
}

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
  const checking = list.some((r) => r.state === "checking"),
    uncertain = list.some((r) => r.state === "unknown"),
    complete = list.length > 0 && list.every((r) => r.state === "sent");
  const title = busy
    ? checking
      ? "Checking accounts…"
      : "Publishing…"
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
              {failed(results).length > 0 && (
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
      if (!key) close();
    } catch (e) {
      warn(message(e));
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
            I checked all accounts for recent posts. I understand that lost
            records cannot prevent duplicates.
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
