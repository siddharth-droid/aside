import { useEffect, useRef, useState } from "react";
import { AnimatePresence, m, useReducedMotion } from "motion/react";
import { Check, Copy } from "lucide-react";
import { cn } from "@/lib/utils";
import { iconSwap, reduced } from "@/lib/motion";
import { IconButton } from "./IconButton";

const COPIED_MS = 1500;

type Props = {
  label: string;
  getText: () => string;
  className?: string;
};

export function CopyButton({ label, getText, className }: Props) {
  const reduceMotion = useReducedMotion();
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  async function copy() {
    try {
      await navigator.clipboard.writeText(getText());
    } catch {
      return;
    }
    setCopied(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), COPIED_MS);
  }

  return (
    <div className={cn("flex items-center gap-1.5", className, copied && "opacity-100")}>
      <span
        role="status"
        className={cn(
          "pointer-events-none text-meta text-muted transition-opacity duration-(--duration-fade) ease-(--ease-enter)",
          copied ? "opacity-100" : "opacity-0",
        )}
      >
        {copied ? "Copied" : ""}
      </span>
      <IconButton label={label} onClick={copy}>
        <span className="grid *:col-start-1 *:row-start-1">
          <AnimatePresence initial={false}>
            <m.span
              key={copied ? "check" : "copy"}
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={reduceMotion ? reduced : iconSwap}
            >
              {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
            </m.span>
          </AnimatePresence>
        </span>
      </IconButton>
    </div>
  );
}
