import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowLeft,
  ChevronRight,
  Copy,
  ExternalLink,
  History as HistoryIcon,
  Image,
  RotateCw,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { Modal, Warning } from "./Dialogs";
import { Logo } from "./Artwork";
import {
  identity,
  accountLabel,
  hasPostText,
  message,
  platforms,
  readPhoto,
  type Draft,
  type Replay,
  type Brand,
  type Platform,
  type Profile,
} from "./model";
import "./posts.css";

type DeliveryState = "sent" | "failed" | "unknown" | "pending";
type Destination = {
  platform: Platform;
  profile: Profile;
  state: DeliveryState;
  detail: string | null;
  link: string | null;
  updated: number;
};
type Post = {
  id: string;
  created: number;
  text: string;
  hasImage: boolean;
  image: string | null;
  remote: string | null;
  channels: Destination[];
};
type Page = { posts: Post[]; more: boolean };
const pageSize = 20;
const labels = {
  sent: "Published",
  failed: "Failed",
  unknown: "Uncertain",
  pending: "Pending",
};
const date = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});
const initial = {
  query: "",
  platform: "",
  status: "",
  from: "",
  until: "",
  offset: 0,
};
function midnight(value: string, next = false) {
  if (!value) return null;
  const local = new Date(value + "T00:00:00");
  if (next) local.setDate(local.getDate() + 1);
  return local.getTime();
}

export function PostHistory({
  brand,
  occupied,
  close,
  duplicate,
  retry,
  deleted,
}: {
  brand: Brand;
  occupied: boolean;
  close: () => void;
  duplicate: (draft: Draft) => void;
  retry: (replay: Replay) => void;
  deleted: (id: string) => void;
}) {
  const [filters, setFilters] = useState(initial);
  const [page, setPage] = useState<Page>();
  const [epoch, refresh] = useState(0);
  const [post, select] = useState<Post>();
  const [expanded, expand] = useState(false);
  const [action, confirm] = useState<"duplicate" | "delete" | "retry">();
  const [busy, wait] = useState(false);
  const [error, warn] = useState("");
  const id = brand.id;
  const filtered = Object.entries(filters).some(
    ([k, v]) => k !== "offset" && !!v,
  );
  const change = (patch: Partial<typeof initial>) =>
    setFilters({ ...filters, offset: 0, ...patch });
  useEffect(() => {
    let current = true;
    setPage(undefined);
    warn("");
    if (filters.from && filters.until && filters.from > filters.until) {
      warn("Choose an end date on or after the start date.");
      return;
    }
    const timer = setTimeout(() => {
      invoke<Page>("list_posts", {
        id,
        filters: {
          ...filters,
          platform: filters.platform || null,
          status: filters.status || null,
          from: midnight(filters.from),
          until: midnight(filters.until, true),
        },
      })
        .then((data) => {
          if (current) setPage(data);
        })
        .catch((e) => {
          if (current) warn(message(e));
        });
    }, 150);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [id, filters, epoch]);

  function back() {
    warn("");
    if (action) confirm(undefined);
    else if (post) {
      expand(false);
      select(undefined);
    } else close();
  }
  async function perform(task: () => Promise<void>) {
    if (busy) return;
    wait(true);
    warn("");
    try {
      await task();
    } catch (e) {
      warn(message(e));
    } finally {
      wait(false);
    }
  }
  const same = (c: Destination) =>
    identity(brand.profiles[c.platform]) === identity(c.profile);
  const failures = post?.channels.filter((c) => c.state === "failed") ?? [];
  const eligible = failures.filter(same);
  async function makeDraft(entry: Post, resend: boolean) {
    const selected = (resend ? eligible : entry.channels.filter(same)).map(
      (c) => c.platform,
    );
    const photo = entry.image
      ? await readPhoto(entry.image, "Saved photo", entry.remote ?? undefined)
      : undefined;
    const draft = {
      text: entry.text,
      photo,
      selected,
      preview: selected[0] ?? "X",
    };
    if (resend) retry({ id: entry.id, draft });
    else duplicate(draft);
  }
  async function remove(entry: Post) {
    await invoke("delete_post", { id, postId: entry.id, confirmed: true });
    deleted(entry.id);
    expand(false);
    select(undefined);
    confirm(undefined);
    if (page?.posts.length === 1 && filters.offset > 0)
      setFilters({
        ...filters,
        offset: Math.max(0, filters.offset - pageSize),
      });
    else refresh((n) => n + 1);
  }
  return (
    <Modal label="Post history" close={busy ? undefined : back}>
      <div className="post-history">
        <div className="row">
          <div className="title">
            {post && (
              <button
                className="icon"
                aria-label="Back"
                disabled={busy}
                onClick={back}
              >
                <ArrowLeft />
              </button>
            )}
            <div>
              <small>{brand.name}</small>
              <h2>{post ? "Post details" : "Post history"}</h2>
            </div>
          </div>
          <button
            aria-label="Close"
            className="icon"
            disabled={busy}
            onClick={close}
          >
            <X />
          </button>
        </div>
        {!post ? (
          <>
            <div className="post-filters">
              <div className="post-search">
                <Search size={16} />
                <input
                  type="search"
                  aria-label="Search posts"
                  placeholder="Search posts"
                  value={filters.query}
                  onChange={(e) => change({ query: e.target.value })}
                />
              </div>
              <select
                aria-label="Platform"
                value={filters.platform}
                onChange={(e) => change({ platform: e.target.value })}
              >
                <option value="">All platforms</option>
                {platforms.map((p) => (
                  <option key={p}>{p}</option>
                ))}
              </select>
              <select
                aria-label="Status"
                value={filters.status}
                onChange={(e) => change({ status: e.target.value })}
              >
                <option value="">All statuses</option>
                {Object.entries(labels).map(([k, v]) => (
                  <option key={k} value={k}>
                    {v}
                  </option>
                ))}
              </select>
            </div>
            <div className="post-dates">
              <label>
                From
                <input
                  type="date"
                  value={filters.from}
                  onChange={(e) => change({ from: e.target.value })}
                />
              </label>
              <label>
                To
                <input
                  type="date"
                  value={filters.until}
                  onChange={(e) => change({ until: e.target.value })}
                />
              </label>
              {filtered && (
                <button
                  className="text-button"
                  onClick={() => setFilters(initial)}
                >
                  Clear filters
                </button>
              )}
            </div>
            <Warning value={error} />
            <div className="post-list" aria-live="polite">
              {!page ? (
                !error && <small>Loading posts…</small>
              ) : page.posts.length === 0 ? (
                <div className="post-empty">
                  <HistoryIcon />
                  <b>{filtered ? "No matching posts" : "No posts saved yet"}</b>
                  <small>
                    {filtered
                      ? "Try changing your search or filters."
                      : "New publishing attempts for this brand will appear here."}
                  </small>
                </div>
              ) : (
                page.posts.map((item) => (
                  <button
                    className="post-row"
                    key={item.id}
                    disabled={busy}
                    onClick={() =>
                      perform(async () =>
                        select(
                          await invoke<Post>("get_post", {
                            id,
                            postId: item.id,
                          }),
                        ),
                      )
                    }
                  >
                    <div>
                      <small>
                        {date.format(item.created)}
                        {item.hasImage && (
                          <>
                            <Image size={14} />
                            Photo
                          </>
                        )}
                      </small>
                      <b>
                        {hasPostText(item.text)
                          ? item.text.trim()
                          : "Photo post"}
                      </b>
                      <div className="post-states">
                        {item.channels.map((c) => (
                          <span
                            className={c.state}
                            key={c.platform}
                            title={c.platform + " · " + accountLabel(c.profile)}
                          >
                            <Logo p={c.platform} size={14} />
                            {c.platform} · {labels[c.state]}
                          </span>
                        ))}
                      </div>
                    </div>
                    <ChevronRight />
                  </button>
                ))
              )}
            </div>
            <footer>
              <small>Saved on this device</small>
              {page && (filters.offset > 0 || page.more) && (
                <>
                  <button
                    className="outline"
                    disabled={!filters.offset}
                    onClick={() =>
                      setFilters({
                        ...filters,
                        offset: filters.offset - pageSize,
                      })
                    }
                  >
                    Previous
                  </button>
                  <small>Page {filters.offset / pageSize + 1}</small>
                  <button
                    className="outline"
                    disabled={!page.more}
                    onClick={() =>
                      setFilters({
                        ...filters,
                        offset: filters.offset + pageSize,
                      })
                    }
                  >
                    Next
                  </button>
                </>
              )}
            </footer>
          </>
        ) : (
          <>
            <small className="post-time">{date.format(post.created)}</small>
            <div className="post-detail">
              <div
                className={expanded ? "post-content expanded" : "post-content"}
              >
                <div className="post-body">
                  {hasPostText(post.text) ? post.text : "Photo post"}
                </div>
                {post.image && (
                  <button
                    type="button"
                    className="post-photo"
                    aria-expanded={expanded}
                    aria-label={expanded ? "Collapse photo" : "Expand photo"}
                    onClick={() => expand(!expanded)}
                  >
                    <img src={post.image} alt="Saved post attachment" />
                  </button>
                )}
              </div>
              {post.channels.map((c) => (
                <div key={c.platform} className="past-channel">
                  <Logo p={c.platform} size={24} />
                  <div>
                    <b>
                      {c.platform} · {accountLabel(c.profile)}
                    </b>
                    <small className={c.state}>
                      {labels[c.state]} · {date.format(c.updated)}
                    </small>
                    {c.detail && <small>{c.detail}</small>}
                    {c.state === "unknown" && (
                      <small>
                        Check this account, then review the matching post in
                        Deliveries before retrying.
                      </small>
                    )}
                    {!same(c) && (
                      <small>
                        {brand.profiles[c.platform]
                          ? "Current account · " +
                            accountLabel(brand.profiles[c.platform]!)
                          : "Account disconnected."}{" "}
                        Original account skipped for duplicates and retries.
                      </small>
                    )}
                  </div>
                  {c.link && (
                    <button
                      className="text-button"
                      disabled={busy}
                      onClick={() =>
                        perform(() =>
                          invoke("open_post", {
                            id,
                            postId: post.id,
                            platform: c.platform,
                          }),
                        )
                      }
                    >
                      View post <ExternalLink />
                    </button>
                  )}
                </div>
              ))}
            </div>
            <Warning value={error} />
            {action ? (
              <div className="post-confirm">
                <p>
                  {action === "delete"
                    ? "Delete this saved post and its image from local history? Published posts and delivery safeguards will remain in place."
                    : action === "duplicate"
                      ? "Replace the current draft with a copy of this post? Nothing will be published."
                      : "Publish this post again to " +
                        eligible
                          .map(
                            (c) =>
                              c.platform + " (" + accountLabel(c.profile) + ")",
                          )
                          .join(", ") +
                        " only?"}
                </p>
                <footer>
                  <button disabled={busy} className="outline" onClick={back}>
                    Cancel
                  </button>
                  <button
                    disabled={busy}
                    className={
                      action === "delete" ? "primary danger" : "primary"
                    }
                    onClick={() =>
                      perform(() =>
                        action === "delete"
                          ? remove(post)
                          : makeDraft(post, action === "retry"),
                      )
                    }
                  >
                    {action === "delete"
                      ? "Delete from history"
                      : action === "duplicate"
                        ? "Replace draft"
                        : "Publish failed channels"}
                  </button>
                </footer>
              </div>
            ) : (
              <footer>
                <button
                  className="danger-link"
                  disabled={busy}
                  onClick={() => confirm("delete")}
                >
                  <Trash2 />
                  Delete
                </button>
                <button
                  className="outline"
                  disabled={busy}
                  onClick={() =>
                    occupied
                      ? confirm("duplicate")
                      : perform(() => makeDraft(post, false))
                  }
                >
                  <Copy />
                  Duplicate
                </button>
                {failures.length > 0 && (
                  <button
                    disabled={busy || !eligible.length}
                    className="primary"
                    onClick={() => confirm("retry")}
                  >
                    <RotateCw />
                    Retry failed
                  </button>
                )}
              </footer>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}
