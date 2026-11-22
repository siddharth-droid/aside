import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Box = { x0: number; y0: number; x1: number; y1: number };

const MIN_SIZE = 8;

const rectOf = (b: Box) => ({
  x: Math.min(b.x0, b.x1),
  y: Math.min(b.y0, b.y1),
  width: Math.abs(b.x1 - b.x0),
  height: Math.abs(b.y1 - b.y0),
});

/**
 * The full-screen overlay for drag-to-ask: the user draws a box over what they want to ask about.
 * Only that region is captured (by Rust, after this overlay has gone). Esc or a click cancels.
 */
export default function Capture() {
  const [box, setBox] = useState<Box | null>(null);
  const [drawing, setDrawing] = useState(false);

  useEffect(() => {
    const reset = listen("capture-start", () => {
      setBox(null);
      setDrawing(false);
    });
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") invoke("cancel_capture");
    };
    window.addEventListener("keydown", onKey);
    return () => {
      reset.then((f) => f());
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const rect = box ? rectOf(box) : null;
  const arm = rect ? Math.round(Math.min(32, Math.max(16, Math.min(rect.width, rect.height) * 0.13))) : 0;

  return (
    <div
      className="capture"
      data-drawing={drawing || undefined}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        setBox({ x0: e.clientX, y0: e.clientY, x1: e.clientX, y1: e.clientY });
        setDrawing(true);
      }}
      onPointerMove={(e) => drawing && setBox((b) => b && { ...b, x1: e.clientX, y1: e.clientY })}
      onPointerUp={() => {
        setDrawing(false);
        const r = box && rectOf(box);
        if (!r || r.width < MIN_SIZE || r.height < MIN_SIZE) {
          invoke("cancel_capture");
          return;
        }
        invoke("finish_capture", { region: r });
      }}
    >
      {rect ? (
        <div className="capture-box" style={{ left: rect.x, top: rect.y, width: rect.width, height: rect.height, ["--arm" as string]: `${arm}px` }}>
          <i className="tl" />
          <i className="tr" />
          <i className="bl" />
          <i className="br" />
        </div>
      ) : (
        <p className="capture-hint">Drag over what you want to ask about · Esc to cancel</p>
      )}
    </div>
  );
}
