import { type ReactNode } from "react";
import { m, useReducedMotion } from "motion/react";
import { cn } from "@/lib/utils";
import { press, pressScale } from "@/lib/motion";
import { useHint } from "./Hint";

type Props = {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  className?: string;
  children: ReactNode;
};

/** A round icon button. Inside a HintGroup it names itself beside the row on hover or keyboard focus. */
export function IconButton({ label, onClick, disabled, className, children }: Props) {
  const reduceMotion = useReducedMotion();
  const hint = useHint();

  return (
    <m.button
      type="button"
      aria-label={label}
      onClick={() => {
        hint?.hide();
        onClick();
      }}
      onPointerEnter={(e) => {
        if (e.pointerType === "mouse") hint?.show(label);
      }}
      onPointerLeave={() => hint?.hide()}
      onFocus={(e) => {
        if (e.currentTarget.matches(":focus-visible")) hint?.show(label, true);
      }}
      onBlur={() => hint?.hide()}
      disabled={disabled}
      whileTap={reduceMotion || disabled ? undefined : { scale: pressScale }}
      transition={press}
      className={cn(
        "grid size-button shrink-0 place-items-center rounded-full text-muted",
        "transition-colors duration-(--duration-fade) ease-(--ease-enter)",
        "hover:bg-fill hover:text-title active:bg-fill-strong",
        "disabled:opacity-50 disabled:hover:bg-transparent disabled:hover:text-muted",
        "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-caret",
        "[&_svg]:size-icon",
        className,
      )}
    >
      {children}
    </m.button>
  );
}
