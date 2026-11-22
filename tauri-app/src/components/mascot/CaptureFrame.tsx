import type { CSSProperties } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, m } from "motion/react";
import { MOTION, type Rect } from "./tokens";

type Props = { rect: Rect | null; color: string; reduced: boolean };

/** Four light corner brackets around the region being captured. */
export function CaptureFrame({ rect, color, reduced }: Props) {
  const short = rect ? Math.min(rect.width, rect.height) : 0;
  const arm = Math.round(Math.min(32, Math.max(16, short * 0.13)));
  const th = short > 160 ? 3 : 2;
  return createPortal(
    <AnimatePresence>
      {rect && (
        <m.div
          key="capture"
          className="aside-capture"
          style={{ left: rect.x, top: rect.y, width: rect.width, height: rect.height, "--arm": `${arm}px`, "--th": `${th}px`, "--bracket": color } as CSSProperties}
          initial={{ opacity: 0, scale: reduced ? 1 : 1.06 }}
          animate={{ opacity: 1, scale: 1, transition: { duration: MOTION.bracketInMs / 1000, ease: "easeOut" } }}
          exit={{ opacity: 0, transition: { duration: MOTION.bracketOutMs / 1000, ease: "easeIn" } }}
        >
          <i className="tl" />
          <i className="tr" />
          <i className="bl" />
          <i className="br" />
        </m.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}
