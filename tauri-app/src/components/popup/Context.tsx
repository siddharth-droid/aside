import { X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { IconButton } from "./IconButton";

/** What the user handed Aside along with their question: a text selection, or a captured region. */
export type Context = { kind: "text"; text: string } | { kind: "image"; thumb: string };

/** A quiet excerpt or thumbnail of the context — no vertical bar or card chrome. */
export function ContextPreview({ context, lines = 2 }: { context: Context; lines?: number }) {
  if (context.kind === "image") {
    return <img className="context-thumb" src={context.thumb} alt="The captured region" />;
  }
  return (
    <p className="context-quote" style={{ WebkitLineClamp: lines }}>
      {context.text}
    </p>
  );
}

/** Quiet attached selection or capture: press Enter to let Aside infer what you need, or type anything. */
export function ContextCard({ context, onRemove }: { context: Context; onRemove: () => void }) {
  return (
    <div className="context-card flex items-start justify-between gap-2">
      <div className="min-w-0 flex-1">
        <ContextPreview context={context} lines={2} />
      </div>
      <IconButton
        label={context.kind === "text" ? "Remove selection" : "Remove capture"}
        onClick={onRemove}
        className="-mt-1 -mr-1 text-faint hover:text-title"
      >
        <X aria-hidden />
      </IconButton>
    </div>
  );
}

/** "Show me": minimal single-line step indicator with quiet inline Back/Next. */
export function StepBar({ index, count, onStep }: { index: number; count: number; onStep: (delta: number) => void }) {
  const done = index < 0;
  return (
    <div className="mt-3 flex items-center justify-between gap-2 border-t border-line pt-2.5 text-meta text-muted">
      <span>
        {done ? "All steps done" : count > 1 ? `Step ${index + 1} of ${count} · click the lit item` : "Lit up on your screen"}
      </span>
      {!done && count > 1 && (
        <div className="flex items-center gap-3">
          <button type="button" className="action-link" onClick={() => onStep(-1)} disabled={index === 0}>
            Back
          </button>
          <button type="button" className="action-link action-link--primary" onClick={() => onStep(1)} disabled={index === count - 1}>
            Next
          </button>
        </div>
      )}
    </div>
  );
}

/** Quiet inline Replace and Copy actions under the latest finished answer. */
export function AnswerActions({ onCopy, onReplace }: { onCopy: () => void; onReplace?: () => void }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  return (
    <div className="mt-3 flex items-center gap-4">
      {onReplace && (
        <button type="button" className="action-link action-link--primary" onClick={onReplace}>
          Replace
          <kbd>Ctrl ↵</kbd>
        </button>
      )}
      <button
        type="button"
        className="action-link"
        onClick={() => {
          onCopy();
          setCopied(true);
          window.clearTimeout(timer.current);
          timer.current = window.setTimeout(() => setCopied(false), 1500);
        }}
      >
        {copied ? "Copied" : "Copy"}
        <kbd>Ctrl ⇧ C</kbd>
      </button>
    </div>
  );
}
