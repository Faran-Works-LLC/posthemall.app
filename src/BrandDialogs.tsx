import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Plus, Trash2 } from "lucide-react";
import { Logo, Badge } from "./Artwork";
import {
  platforms,
  message,
  type Brand,
  type History,
  type Library,
} from "./model";

import { Modal, Warning } from "./Dialogs";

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
