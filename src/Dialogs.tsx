import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import { readPhoto, message, type Photo } from "./model";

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
export function Close({ close }: { close: () => void }) {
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
