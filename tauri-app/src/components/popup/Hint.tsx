import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { cn } from "@/lib/utils";

/** First hint waits for real intent; once one has shown, moving to a neighbour names it at once. */
const DELAY_MS = 500;
const SKIP_MS = 300;

type HintApi = { show: (label: string, now?: boolean) => void; hide: () => void };

const HintContext = createContext<HintApi | null>(null);

/** Lets an icon button name itself in the hint of the group it sits in (no-op outside one). */
export function useHint() {
  return useContext(HintContext);
}

/**
 * A row of icon buttons that names the hovered or focused one in plain text beside the row,
 * inside the shape. It replaces floating tooltips: nothing appears outside the one shape, and
 * because it is cleared on click, blur and window blur, it can never outlive the panel.
 * Reports the label's width (or null when hidden) so the input can fade out underneath it.
 */
export function HintGroup({
  children,
  active = true,
  onWidth,
}: {
  children: ReactNode;
  /** While false (the panel closing or hidden) the hint is cleared and stays away. */
  active?: boolean;
  onWidth?: (width: number | null) => void;
}) {
  const [label, setLabel] = useState<string | null>(null);
  const [shown, setShown] = useState(false);
  const shownRef = useRef(false);
  const hiddenAt = useRef(0);
  const timer = useRef<number | undefined>(undefined);
  const labelRef = useRef<HTMLSpanElement>(null);

  const reveal = useCallback((next: string) => {
    setLabel(next);
    setShown(true);
    shownRef.current = true;
  }, []);

  const hide = useCallback(() => {
    window.clearTimeout(timer.current);
    if (!shownRef.current) return;
    shownRef.current = false;
    hiddenAt.current = Date.now();
    setShown(false);
  }, []);

  const activeRef = useRef(active);
  activeRef.current = active;
  useEffect(() => {
    if (!active) hide();
  }, [active, hide]);

  const show = useCallback(
    (next: string, now = false) => {
      window.clearTimeout(timer.current);
      if (!activeRef.current) return;
      if (now || shownRef.current || Date.now() - hiddenAt.current < SKIP_MS) reveal(next);
      else timer.current = window.setTimeout(() => reveal(next), DELAY_MS);
    },
    [reveal],
  );

  // The window losing focus or hiding (Settings opening, a capture, closing) clears it.
  useEffect(() => {
    const onHidden = () => {
      if (document.visibilityState === "hidden") hide();
    };
    window.addEventListener("blur", hide);
    document.addEventListener("visibilitychange", onHidden);
    return () => {
      window.removeEventListener("blur", hide);
      document.removeEventListener("visibilitychange", onHidden);
      window.clearTimeout(timer.current);
    };
  }, [hide]);

  useLayoutEffect(() => {
    onWidth?.(shown && labelRef.current ? labelRef.current.offsetWidth : null);
  }, [shown, label, onWidth]);

  return (
    <HintContext.Provider value={{ show, hide }}>
      <div className="relative flex gap-0.5">
        <span
          ref={labelRef}
          aria-hidden
          className={cn(
            "pointer-events-none absolute top-1/2 right-full mr-2 -translate-y-1/2 whitespace-nowrap text-meta text-muted",
            "transition-opacity duration-(--duration-fade) ease-(--ease-enter)",
            shown ? "opacity-100" : "opacity-0",
          )}
        >
          {label}
        </span>
        {children}
      </div>
    </HintContext.Provider>
  );
}
