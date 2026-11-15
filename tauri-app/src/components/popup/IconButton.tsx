import { useState, type ReactNode } from "react";
import { m, useReducedMotion } from "motion/react";
import { cn } from "@/lib/utils";
import { press, pressScale } from "@/lib/motion";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

type Props = {
  /** Tooltip text and accessible name. */
  label: string;
  onClick: () => void;
  disabled?: boolean;
  /** Keeps the tooltip open, e.g. to show "Copied". */
  tooltipOpen?: boolean;
  className?: string;
  children: ReactNode;
};

/** 28px icon button with a tooltip (left of the button, so it fits the 56px compact window). */
export function IconButton({ label, onClick, disabled, tooltipOpen, className, children }: Props) {
  const reduceMotion = useReducedMotion();
  const [hovered, setHovered] = useState(false);

  return (
    <Tooltip open={hovered || tooltipOpen} onOpenChange={setHovered}>
      <TooltipTrigger asChild>
        <m.button
          type="button"
          aria-label={label}
          onClick={onClick}
          disabled={disabled}
          whileTap={reduceMotion || disabled ? undefined : { scale: pressScale }}
          transition={press}
          className={cn(
            "grid size-button shrink-0 place-items-center rounded-control text-graphite",
            "hover:bg-haze active:bg-haze-strong disabled:opacity-60 disabled:hover:bg-transparent",
            "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent",
            "[&_svg]:size-icon",
            className,
          )}
        >
          {children}
        </m.button>
      </TooltipTrigger>
      <TooltipContent side="left">{label}</TooltipContent>
    </Tooltip>
  );
}
