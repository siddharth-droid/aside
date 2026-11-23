import { ChevronDown, ChevronUp, Copy, Check, Replace, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { IconButton } from "./IconButton";

/** What the user handed Aside along with their question: a text selection, or a captured region. */
export type Context = { kind: "text"; text: string } | { kind: "image"; thumb: string };

export type Action = "explain" | "translate" | "rewrite";

const ACTIONS: { action: Action; label: string; keys: string; image: boolean }[] = [
  { action: "explain", label: "Explain", keys: "Enter", image: true },
  { action: "translate", label: "Translate", keys: "Ctrl T", image: false },
  { action: "rewrite", label: "Rewrite", keys: "Ctrl R", image: false },
];

export const ACTION_LABEL: Record<Action, string> = {
  explain: "Explain",
  translate: "Translate",
  rewrite: "Rewrite",
};

/** A short excerpt or thumbnail of the context, as shown with a question. */
export function ContextPreview({ context, lines = 3 }: { context: Context; lines?: number }) {
  if (context.kind === "image") {
    return <img className="context-thumb" src={context.thumb} alt="The captured region" />;
  }
  return (
    <blockquote className="context-quote" style={{ WebkitLineClamp: lines }}>
      {context.text}
    </blockquote>
  );
}

/** The context waiting to be asked about, with its one-key actions. */
export function ContextCard({
  context,
  onAction,
  onRemove,
}: {
  context: Context;
  onAction: (action: Action) => void;
  onRemove: () => void;
}) {
  const actions = ACTIONS.filter((a) => context.kind === "text" || a.image);
  return (
    <div className="context-card">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <p className="mb-1.5 text-meta text-muted">{context.kind === "text" ? "Your selection" : "Your capture"}</p>
          <ContextPreview context={context} />
        </div>
        <IconButton label={context.kind === "text" ? "Don't send the selection" : "Don't send the capture"} onClick={onRemove}>
          <X aria-hidden />
        </IconButton>
      </div>
      <div className="mt-3 flex flex-wrap items-center gap-1.5">
        {actions.map((a) => (
          <button key={a.action} className="chip" onClick={() => onAction(a.action)}>
            {a.label}
            <kbd>{a.keys}</kbd>
          </button>
        ))}
        <span className="ml-1 text-meta text-muted">or type a question</span>
      </div>
    </div>
  );
}

/** "Show me": which lit step the user is on, with back and next. Clicking the lit item also moves on. */
export function StepBar({ index, count, onStep }: { index: number; count: number; onStep: (delta: number) => void }) {
  const done = index < 0;
  return (
    <div className="mt-3 flex flex-wrap items-center gap-1.5">
      <span className="mr-1 text-meta text-muted">
        {done ? "All steps done" : count > 1 ? `Step ${index + 1} of ${count} · click the lit item to go on` : "Lit up on your screen"}
      </span>
      {!done && count > 1 && (
        <>
          <button className="chip" onClick={() => onStep(-1)} disabled={index === 0}>
            <ChevronUp aria-hidden />
            Back
            <kbd>Ctrl ↑</kbd>
          </button>
          <button className="chip" onClick={() => onStep(1)} disabled={index === count - 1}>
            <ChevronDown aria-hidden />
            Next
            <kbd>Ctrl ↓</kbd>
          </button>
        </>
      )}
    </div>
  );
}

/** Copy, and (when the answer came from a selection) replace the selection in the user's app. */
export function AnswerActions({ onCopy, onReplace }: { onCopy: () => void; onReplace?: () => void }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  return (
    <div className="mt-3 flex flex-wrap items-center gap-1.5">
      <button
        className="chip"
        onClick={() => {
          onCopy();
          setCopied(true);
          window.clearTimeout(timer.current);
          timer.current = window.setTimeout(() => setCopied(false), 1500);
        }}
      >
        {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
        {copied ? "Copied" : "Copy"}
        <kbd>Ctrl Shift C</kbd>
      </button>
      {onReplace && (
        <button className="chip" onClick={onReplace}>
          <Replace aria-hidden />
          Replace selection
          <kbd>Ctrl Enter</kbd>
        </button>
      )}
    </div>
  );
}
