import { Fragment, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./icons";

export type View = "dashboard" | "stats" | "wrapped" | "data";

/** The page items, in rail order, with the separator sitting after the second. */
const ITEMS: [View, string][] = [
  ["dashboard", "Dashboard"],
  ["stats", "Stats"],
  ["wrapped", "Wrapped"],
  ["data", "Data"],
];

/** Floating pill rail shared by every page. One nav column, one glowing
 *  indicator that slides to the active item. */
export function Rail({ view, go }: { view: View; go: (v: View) => void }) {
  const idx = Math.max(0, ITEMS.findIndex(([v]) => v === view));
  const btn = useRef<(HTMLButtonElement | null)[]>([]);
  const [off, setOff] = useState(0);
  // Measured, not computed: the indicator sits exactly on the active button
  // whatever the gaps or the separator do.
  useLayoutEffect(() => {
    const el = btn.current[idx];
    if (el) setOff(el.offsetTop);
  }, [idx]);
  return (
    <aside className="g-rail">
      <nav className="g-nav">
        <span className="g-navind" style={{ transform: `translateY(${off}px)` }} aria-hidden="true" />
        {ITEMS.map(([v, label], i) => (
          <Fragment key={v}>
            {i === 2 && <span className="g-nav-sep" aria-hidden="true" />}
            <button
              ref={(el) => { btn.current[i] = el; }}
              className={`g-navitem${v === view ? " on" : ""}`}
              onClick={() => go(v)}
              title={label}
              aria-label={label}
              aria-pressed={v === view}
            >
              <Icon name={v} />
            </button>
          </Fragment>
        ))}
      </nav>
    </aside>
  );
}
