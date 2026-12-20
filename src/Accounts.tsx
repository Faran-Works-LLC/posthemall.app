import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowLeft,
  ExternalLink,
  LoaderCircle,
  LockKeyhole,
} from "lucide-react";
import { Logo } from "./Artwork";
import {
  platforms,
  identity,
  operationId,
  type Profile,
  message,
  type Brand,
  type Library,
  type Platform,
} from "./model";

import { Modal, Close, Warning } from "./Dialogs";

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
