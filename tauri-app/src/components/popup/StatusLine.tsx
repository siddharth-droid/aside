import { useEffect, useState } from "react";
import { m, useReducedMotion } from "motion/react";
import ShinyText from "@/components/ShinyText";
import { pulse } from "@/lib/motion";

/** Resolved value of a colour token, kept current when the system theme changes.
 *  Shiny Text parses its colours itself, so it cannot take `var(...)`. */
function useToken(name: string) {
  const read = () => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const [value, setValue] = useState(read);
  useEffect(() => {
    const scheme = window.matchMedia("(prefers-color-scheme: dark)");
    const update = () => setValue(read());
    scheme.addEventListener("change", update);
    return () => scheme.removeEventListener("change", update);
  }, [name]);
  return value;
}

/** Progress such as 'Searching for "query"', shown until the answer's text starts. */
export function StatusLine({ text }: { text: string }) {
  const reduceMotion = useReducedMotion();
  const graphite = useToken("--graphite");
  const paper = useToken("--paper");

  return (
    <div role="status" className="flex items-center gap-2 text-meta">
      <m.span
        aria-hidden
        className="size-dot shrink-0 rounded-full bg-accent"
        animate={reduceMotion ? undefined : { opacity: [1, 0.4, 1] }}
        transition={pulse}
      />
      <ShinyText text={text} color={graphite} shineColor={paper} />
    </div>
  );
}
