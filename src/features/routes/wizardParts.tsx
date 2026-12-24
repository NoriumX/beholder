import type { ComponentType, ReactNode } from "react";
import clsx from "clsx";
import { Loader2 } from "lucide-react";

export function Footer({ children }: { children: ReactNode }) {
  return <div className="flex items-center justify-end gap-2 border-t border-line px-4 py-3">{children}</div>;
}

export function Spinner({ size, className }: { size?: number; className?: string }) {
  return <Loader2 size={size} aria-hidden="true" className={clsx("animate-spin", className)} />;
}

export function IconDisc({
  icon: Icon,
  tone = "muted",
}: {
  icon: ComponentType<{ size?: number }>;
  tone?: "muted" | "danger";
}) {
  return (
    <span
      className={
        tone === "danger"
          ? "flex h-10 w-10 shrink-0 items-center justify-center rounded-full bg-danger/14 text-danger"
          : "flex h-10 w-10 shrink-0 items-center justify-center rounded-full bg-surface-2 text-muted"
      }
    >
      <Icon size={18} />
    </span>
  );
}
