import { useState, type ReactNode } from "react";
import { m, useReducedMotion } from "motion/react";
import { cn } from "@/lib/utils";
import { press, pressScale } from "@/lib/motion";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

type Props = {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  tooltipOpen?: boolean;
  className?: string;
  children: ReactNode;
};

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
      </TooltipTrigger>
      <TooltipContent side="left">{label}</TooltipContent>
    </Tooltip>
  );
}
