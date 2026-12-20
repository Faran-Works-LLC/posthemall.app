import { version } from "../package.json";
import foldLogo from "../graphics/web/fold.png?inline";
import { useEffect, useRef, useState } from "react";
import {
  Info,
  CheckCircle2,
  ChevronRight,
  ChevronLeft,
  Plus,
} from "lucide-react";
import { Badge } from "./Artwork";
import { Modal } from "./Dialogs";
import { platforms, type Library } from "./model";

export function BrandSwitcher({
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
    const el = rail.current;
    if (!el) return;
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
    const el = rail.current;
    if (!el) return;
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

export function Wordmark({ disabled = false }: { disabled?: boolean }) {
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
