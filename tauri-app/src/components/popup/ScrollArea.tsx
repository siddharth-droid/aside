import { useLayoutEffect, useRef, useState, type PointerEvent, type ReactNode, type RefObject } from "react";
import { cn, sizeToken } from "@/lib/utils";

const SCROLL_HIDE_MS = 800;

const autoScrolls = new WeakMap<HTMLElement, number>();

export function scrollToEnd(viewport: HTMLElement) {
  const end = viewport.scrollHeight - viewport.clientHeight;
  if (Math.abs(viewport.scrollTop - end) < 1) return;
  autoScrolls.set(viewport, end);
  viewport.scrollTop = end;
}

type Props = {
  viewportRef: RefObject<HTMLDivElement | null>;
  locked: boolean;
  onUserScroll: (viewport: HTMLDivElement) => void;
  children: ReactNode;
};

export function ScrollArea({ viewportRef, locked, onUserScroll, children }: Props) {
  const trackRef = useRef<HTMLDivElement>(null);
  const thumbRef = useRef<HTMLDivElement>(null);
  const hideTimer = useRef<number | undefined>(undefined);
  const drag = useRef<{ y: number; scrollTop: number } | null>(null);
  const [overflowing, setOverflowing] = useState(false);
  const [scrolling, setScrolling] = useState(false);
  const [dragging, setDragging] = useState(false);

  function updateThumb() {
    const viewport = viewportRef.current;
    const track = trackRef.current;
    const thumb = thumbRef.current;
    if (!viewport || !track || !thumb) return;
    const { scrollHeight, clientHeight, scrollTop } = viewport;
    const range = scrollHeight - clientHeight;
    setOverflowing(range > 1);
    if (range <= 1) return;
    const trackHeight = track.clientHeight;
    const height = Math.max(sizeToken("--size-scrollbar-min"), (trackHeight * clientHeight) / scrollHeight);
    thumb.style.height = `${height}px`;
    thumb.style.transform = `translateY(${((trackHeight - height) * scrollTop) / range}px)`;
  }

  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    updateThumb();
    const observer = new ResizeObserver(updateThumb);
    observer.observe(viewport);
    if (viewport.firstElementChild) observer.observe(viewport.firstElementChild);
    return () => {
      observer.disconnect();
      window.clearTimeout(hideTimer.current);
    };
  }, []);

  function onScroll() {
    const viewport = viewportRef.current;
    if (!viewport) return;
    updateThumb();
    const expected = autoScrolls.get(viewport);
    autoScrolls.delete(viewport);
    if (expected !== undefined && Math.abs(viewport.scrollTop - expected) < 1) return;
    setScrolling(true);
    window.clearTimeout(hideTimer.current);
    hideTimer.current = window.setTimeout(() => setScrolling(false), SCROLL_HIDE_MS);
    onUserScroll(viewport);
  }

  function onThumbDown(e: PointerEvent<HTMLDivElement>) {
    const viewport = viewportRef.current;
    if (!viewport || e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { y: e.clientY, scrollTop: viewport.scrollTop };
    setDragging(true);
  }

  function onThumbMove(e: PointerEvent<HTMLDivElement>) {
    const viewport = viewportRef.current;
    const track = trackRef.current;
    const thumb = thumbRef.current;
    if (!drag.current || !viewport || !track || !thumb) return;
    const travel = track.clientHeight - thumb.offsetHeight;
    if (travel <= 0) return;
    const range = viewport.scrollHeight - viewport.clientHeight;
    viewport.scrollTop = drag.current.scrollTop + ((e.clientY - drag.current.y) * range) / travel;
  }

  function endDrag() {
    drag.current = null;
    setDragging(false);
  }

  const available = overflowing && !locked;

  return (
    <div className="group/scroll relative min-h-0 flex-1">
      <div
        ref={viewportRef}
        onScroll={onScroll}
        className={cn("scrollbar-none h-full", locked ? "overflow-y-hidden" : "overflow-y-auto")}
      >
        {children}
      </div>
      <div ref={trackRef} aria-hidden className="pointer-events-none absolute inset-y-1 right-0 w-3">
        <div
          ref={thumbRef}
          onPointerDown={onThumbDown}
          onPointerMove={onThumbMove}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
          onWheel={(e) => viewportRef.current?.scrollBy({ top: e.deltaY })}
          className={cn(
            "absolute top-0 right-0 flex w-3 justify-center opacity-0",
            "transition-opacity duration-(--duration-fade) ease-(--ease-enter)",
            available && "pointer-events-auto group-hover/scroll:opacity-100",
            available && (scrolling || dragging) && "opacity-100",
          )}
        >
          <div className="h-full w-scrollbar rounded-full bg-muted/45" />
        </div>
      </div>
    </div>
  );
}
