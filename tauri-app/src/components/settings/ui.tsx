import type { ButtonHTMLAttributes, InputHTMLAttributes, ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * Building blocks for Settings and Welcome, in the panel's language (docs/design.md, "Settings"):
 * grouped cards on the surface, hairline rows, quiet controls, the panel's tokens in both looks.
 */

export function Section({ title, hint, children }: { title: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <section className="set-section">
      <h2 className="set-title">{title}</h2>
      <div className="set-card">{children}</div>
      {hint && <p className="set-hint">{hint}</p>}
    </section>
  );
}

/** One line in a card: a label (and optional detail) on the left, controls on the right. */
export function Row({ label, detail, children, stack }: { label: ReactNode; detail?: ReactNode; children?: ReactNode; stack?: boolean }) {
  return (
    <div className={cn("set-row", stack && "set-row--stack")}>
      <div className="min-w-0 flex-1">
        <div className="set-label">{label}</div>
        {detail && <div className="set-detail">{detail}</div>}
      </div>
      {children && <div className="set-controls">{children}</div>}
    </div>
  );
}

export function Button({ primary, className, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { primary?: boolean }) {
  return <button {...props} className={cn("set-button", primary && "set-button--primary", className)} />;
}

export function Field({ className, ...props }: InputHTMLAttributes<HTMLInputElement>) {
  return <input {...props} className={cn("set-field", className)} spellCheck={false} />;
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (checked: boolean) => void; label: string }) {
  return (
    <button role="switch" aria-checked={checked} aria-label={label} className="set-switch" onClick={() => onChange(!checked)}>
      <span />
    </button>
  );
}

/** A few mutually exclusive options, all visible at once. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T | null;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
  label: string;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="set-segmented">
      {options.map((o) => (
        <button key={o.value} role="radio" aria-checked={value === o.value} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function ErrorText({ children }: { children: ReactNode }) {
  return children ? <p className="set-error">{children}</p> : null;
}
