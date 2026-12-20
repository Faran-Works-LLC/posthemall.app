import {
  Bookmark,
  ChartNoAxesColumn,
  Ellipsis,
  Globe2,
  Heart,
  MessageCircle,
  Repeat2,
  Send,
  Share,
  ThumbsUp,
  UserRound,
  Image as ImageIcon,
} from "lucide-react";
import {
  hasPostText,
  platforms,
  type Platform,
  type Brand,
  type Draft,
} from "./model";

export function Logo({ p, size = 27 }: { p: Platform; size?: number }) {
  return (
    <span
      aria-hidden
      className={"logo " + p}
      style={{ width: size, height: size }}
    >
      <svg viewBox="0 0 24 24" fill="currentColor">
        {p === "X" && (
          <path
            d="M 4 4 L 10.1 4 L 13.7 9.2 L 18.2 4 H20.2 L14.6 10.5 L20.9 20 H14.9 L10.8 14.1 L5.8 20 H3.8 L9.9 12.8 Z M6.8 5.5 L15.7 18.5 H18.1 L9.3 5.5 Z"
            fillRule="evenodd"
          />
        )}
        {p === "Facebook" && (
          <path d="M14 24v-9h3l.7-4h-3.8V8.8c0-1.1.4-2 2.1-2h2V3.5C13 2.5 9.5 4 9.5 9v2H6v4h3.5v9Z" />
        )}
        {p === "Instagram" && (
          <g stroke="white" strokeWidth="1.9" fill="none">
            <rect x="3.8" y="3.8" width="16.4" height="16.4" rx="5" />
            <circle cx="12" cy="12" r="4" />
            <circle cx="17" cy="7" r="1.15" fill="white" stroke="none" />
          </g>
        )}
        {p === "LinkedIn" && (
          <>
            <circle cx="5.5" cy="5.6" r="2.1" />
            <path d="M3.7 9h3.7v11H3.7zM9.4 9H13v1.5c.7-1.2 2-1.9 3.6-1.9 3.4 0 4.2 2.2 4.2 5.2V20H17v-5.6c0-1.5-.3-2.6-1.8-2.6-1.7 0-2.1 1.3-2.1 2.8V20H9.4Z" />
          </>
        )}
      </svg>
    </span>
  );
}
export function Badge({ name, i }: { name: string; i: number }) {
  const words = name.trim().split(/\s+/);
  const initials =
    words.length > 1
      ? words
          .slice(0, 2)
          .map((w) => Array.from(w)[0])
          .join("")
      : Array.from(name).slice(0, 2).join("");
  return <span className={"badge b" + (i % 4)}>{initials.toUpperCase()}</span>;
}
function AirMail() {
  return (
    <svg className="airmail" aria-hidden viewBox="0 0 170 98">
      <g fill="#e4f7ed">
        <circle cx="83" cy="51" r="41" />
        <circle cx="48" cy="62" r="20" />
        <circle cx="126" cy="62" r="24" />
        <circle cx="34" cy="70" r="12" />
        <circle cx="148" cy="72" r="10" />
      </g>
      <path
        d="M5 75C20 89 55 88 53 69C53 58 39 62 42 74C47 93 72 79 84 65"
        fill="none"
        stroke="#599d85"
        strokeWidth="1.6"
        strokeDasharray="4 4"
        strokeLinecap="round"
      />
      <path fill="#52cc9c" d="M60 40 136 13 91 54Z" />
      <path fill="#087957" d="M82 49 136 13 89 70Z" />
      <path fill="#004f41" d="M89 70 98 52 105 59Z" />
      <path fill="#13ab78" d="M88 54 136 13 117 72Z" />
      <path
        fill="#efa84c"
        d="M39 29l5-1 1-5 1 5 5 1-5 1-1 5-1-5zM139 45l3-1 1-3 1 3 3 1-3 1-1 3-1-3zM98 7l2-1 1-2 1 2 2 1-2 1-1 2-1-2z"
      />
    </svg>
  );
}
export function Preview({
  brand,
  draft,
  onChange,
}: {
  brand: Brand;
  draft: Draft;
  onChange: (p: Platform) => void;
}) {
  const { preview: p, text, photo } = draft;
  const account = brand.profiles[p];
  const icons = {
    X: [MessageCircle, Repeat2, Heart, ChartNoAxesColumn, Bookmark, Share],
    Facebook: [ThumbsUp, MessageCircle, Share],
    LinkedIn: [ThumbsUp, MessageCircle, Repeat2, Send],
    Instagram: [Heart, MessageCircle, Send, Bookmark],
  }[p];
  const caption = hasPostText(text) && <p className="caption">{text}</p>;
  return (
    <aside className="preview">
      <div className="row">
        <h2>Preview</h2>
        <div className="tabs">
          {platforms.map((x) => (
            <button
              key={x}
              aria-label={"Preview on " + x}
              title={"Preview on " + x}
              aria-pressed={p === x}
              onClick={() => onChange(x)}
            >
              <Logo p={x} size={19} />
            </button>
          ))}
        </div>
      </div>
      <div className="feed" key={p + brand.id}>
        <article>
          <div className="person">
            <span className="avatar">
              {account ? (
                Array.from(account.name)[0].toUpperCase()
              ) : (
                <UserRound fill="currentColor" size={20} />
              )}
            </span>
            <div>
              <b>
                {account?.name ??
                  (p === "Facebook" ? "Your Page" : "Your name")}
              </b>
              <small>
                {p === "Instagram" || p === "X" ? (
                  "@" + (account?.handle ?? "username") + " · now"
                ) : (
                  <>
                    Just now · <Globe2 size={12} />
                  </>
                )}
              </small>
            </div>
            <Ellipsis size={19} />
          </div>
          {!photo && !caption ? (
            <div className="empty">
              <AirMail />
              <b>Your post will appear here</b>
              <span>Start writing or add an image.</span>
            </div>
          ) : (
            <>
              {p !== "Instagram" && caption}
              {photo ? (
                <img
                  src={photo.data}
                  className={"picture " + (p === "X" ? "rounded" : "")}
                  alt="Attached image"
                />
              ) : (
                p === "Instagram" && (
                  <div className="no-image">
                    <ImageIcon />
                    Image required
                  </div>
                )
              )}
            </>
          )}
          <div className="actions" aria-hidden>
            {icons.map((Icon, i) => (
              <Icon size={17} key={i} />
            ))}
          </div>
          {p === "Instagram" && caption}
        </article>
        <small className="preview-label">{p} preview</small>
      </div>
    </aside>
  );
}
