import { X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { IconButton } from "./IconButton";

/** What the user handed Aside along with their question: a text selection, a dropped file, or a captured region. */
export type Context =
  | { kind: "text"; text: string }
  | { kind: "image"; thumb: string }
  | { kind: "file"; name: string; content: string; truncated?: boolean };

export type QuickAction = {
  id: string;
  label: string;
  instruction: string;
  replace: boolean;
};

/** A quiet excerpt, filename, or thumbnail of the context, with no vertical bar or card chrome. */
export function ContextPreview({
  context,
  lines = 2,
  onRemove,
}: {
  context: Context;
  lines?: number;
  onRemove?: () => void;
}) {
  if (context.kind === "image") {
    return (
      <div
        className="group relative inline-block max-w-full align-top"
        style={{ position: "relative", display: "inline-block", maxWidth: "100%" }}
      >
        <img className="context-thumb" src={context.thumb} alt="The captured region" />
        {onRemove && (
          <button
            type="button"
            onClick={onRemove}
            aria-label="Remove image"
            style={{
              position: "absolute",
              top: 6,
              right: 6,
              width: 22,
              height: 22,
              borderRadius: 999,
              display: "grid",
              placeItems: "center",
              padding: 0,
              border: 0,
              background: "rgba(17, 17, 17, 0.78)",
              boxShadow: "0 0 0 1px rgba(255, 255, 255, 0.16), 0 2px 6px rgba(0, 0, 0, 0.28)",
              backdropFilter: "blur(8px)",
              color: "#f4f4f2",
              cursor: "pointer",
            }}
            className="opacity-85 transition-opacity duration-150 hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-caret"
          >
            <X size={12} strokeWidth={2} aria-hidden />
          </button>
        )}
      </div>
    );
  }
  if (context.kind === "file") {
    return (
      <div className="min-w-0">
        <p className="truncate text-meta font-medium text-title">
          {context.name}
          {context.truncated ? <span className="font-normal text-faint"> · first 32 KB</span> : null}
        </p>
        <p className="context-quote mt-0.5" style={{ WebkitLineClamp: Math.max(1, lines - 1) }}>
          {context.content}
        </p>
      </div>
    );
  }
  return (
    <p className="context-quote" style={{ WebkitLineClamp: lines }}>
      {context.text}
    </p>
  );
}

/** Quiet attached selection, file, or capture: press Enter to let Aside infer what you need, or pick a one-key action. */
export function ContextCard({
  context,
  actions,
  onAction,
  onRemove,
}: {
  context: Context;
  actions?: QuickAction[];
  onAction?: (action: QuickAction) => void;
  onRemove: () => void;
}) {
  return (
    <div className="context-card">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <ContextPreview
            context={context}
            lines={2}
            onRemove={context.kind === "image" ? onRemove : undefined}
          />
        </div>
        {context.kind !== "image" && (
          <IconButton
            label={context.kind === "text" ? "Remove selection" : "Remove file"}
            onClick={onRemove}
            className="-mt-1 -mr-1 text-muted hover:text-title"
          >
            <X aria-hidden />
          </IconButton>
        )}
      </div>
      {actions && actions.length > 0 && onAction && (
        <div className="mt-2.5 flex flex-wrap items-center gap-x-3.5 gap-y-1">
          {actions.map((action, i) => (
            <button
              key={action.id}
              type="button"
              className="action-link"
              onClick={() => onAction(action)}
            >
              {action.label}
              {i < 7 && <kbd>Alt {i + 1}</kbd>}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** "Show me": minimal single-line step indicator with quiet inline Back/Next and Stop. */
export function StepBar({
  index,
  count,
  guiding = false,
  checking = false,
  onStep,
  onStop,
}: {
  index: number;
  count: number;
  guiding?: boolean;
  checking?: boolean;
  onStep: (delta: number) => void;
  onStop?: () => void;
}) {
  const done = !checking && index < 0;
  const label = checking
    ? "Guiding · checking next step… · Esc to stop"
    : done
      ? "All steps done"
      : guiding
        ? count > 1
          ? `Guiding · step ${index + 1} of ${count} · Esc to stop`
          : "Guiding · click the lit item · Esc to stop"
        : count > 1
          ? `Step ${index + 1} of ${count} · click the lit item`
          : "Lit up on your screen";

  return (
    <div className="mt-3 flex items-center justify-between gap-2 border-t border-line pt-2.5 text-meta text-muted">
      <span className="min-w-0 truncate">{label}</span>
      {!done && (
        <div className="flex shrink-0 items-center gap-3">
          {!checking && count > 1 && (
            <>
              <button type="button" className="action-link" onClick={() => onStep(-1)} disabled={index === 0}>
                Back
              </button>
              <button type="button" className="action-link action-link--primary" onClick={() => onStep(1)} disabled={index === count - 1}>
                Next
              </button>
            </>
          )}
          {onStop && (guiding || checking || count > 0) && (
            <button type="button" className="action-link" onClick={onStop}>
              Stop
              <kbd>Esc</kbd>
            </button>
          )}
        </div>
      )}
    </div>
  );
}

export type ToolApprovalRequest = {
  id: string;
  server_name: string;
  tool_name: string;
  arguments: string;
  destructive: boolean;
};

/** Inline MCP "Ask first" confirmation bar inside the Island panel (zero modals). */
export function ToolApprovalBar({
  request,
  onDecision,
}: {
  request: ToolApprovalRequest;
  onDecision: (decision: "allow" | "always" | "deny") => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const compact = request.arguments.replace(/\s+/g, " ").trim();
  const hasArgs = compact.length > 0 && compact !== "{}";

  return (
    <div className="mt-3 border-t border-line pt-3">
      <p className="text-[13px] font-medium leading-[18px] text-title">
        Allow {request.server_name} to run {request.tool_name}?
      </p>
      {hasArgs && (
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="mt-1.5 block w-full text-left font-mono text-code text-muted hover:text-title"
          aria-expanded={expanded}
        >
          {expanded ? (
            <pre className="max-h-36 overflow-auto rounded-code bg-code p-2 whitespace-pre-wrap break-all">
              {request.arguments}
            </pre>
          ) : (
            <span className="block truncate">{compact}</span>
          )}
        </button>
      )}
      <div className="mt-2.5 flex items-center gap-4">
        <button
          type="button"
          className="action-link action-link--primary"
          onClick={() => onDecision("allow")}
        >
          Allow
          <kbd>Ctrl ↵</kbd>
        </button>
        {!request.destructive && (
          <button
            type="button"
            className="action-link"
            onClick={() => onDecision("always")}
          >
            Always allow
          </button>
        )}
        <button
          type="button"
          className="action-link"
          onClick={() => onDecision("deny")}
        >
          Deny
          <kbd>Esc</kbd>
        </button>
      </div>
    </div>
  );
}

/** Quiet inline Replace, Copy and Speak actions under the latest finished answer. */
export function AnswerActions({
  onCopy,
  onReplace,
  speaking,
  onSpeak,
}: {
  onCopy: () => void;
  onReplace?: () => void;
  speaking?: boolean;
  onSpeak?: () => void;
}) {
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
      {onSpeak && (
        <button type="button" className="action-link" onClick={onSpeak}>
          {speaking ? "Stop" : "Speak"}
        </button>
      )}
    </div>
  );
}
