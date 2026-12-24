import clsx from "clsx";
import { Inbox, X } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { qError } from "../../lib/query";
import { useLabCommand } from "../../queries/lab";
import type { CatalogModule } from "./catalog";
import type { Proposal } from "./proposals";

interface Props {
  items: Proposal[];
  modules: CatalogModule[];
  selected?: string;
  open: (id: string) => void;
}

export function ProposalList({ items, modules, selected, open }: Props) {
  const review = useLabCommand<{ id: string; revision?: string }>("lab_proposal_review");
  if (!items.length) return null;
  return <section aria-label="Agent proposals" className="my-3 space-y-1 rounded-xl border border-accent/30 p-2">
    <h3 className="flex items-center gap-2 px-1.5 py-1 font-medium text-accent">
      <Inbox size={14} /> Agent proposals · {items.length}
    </h3>
    {items.map(({ id, draft }) => {
      const module = modules.find((m) => m.file === draft.file);
      const stale = module?.revision !== draft.revision;
      return <div key={id} className={clsx("flex items-center rounded-lg hover:bg-surface-2", selected === id && "bg-surface-2")}>
        <button type="button" aria-current={selected === id ? "page" : undefined}
          disabled={!module || review.isPending} className="focus-ring min-w-0 flex-1 p-1.5 text-left"
          onClick={() => stale ? review.mutate({ id, revision: module?.revision }, { onSuccess: () => open(id) }) : open(id)}>
          <span className="block truncate font-medium" title={draft.name}>{draft.name}</span>
          <span className={clsx("block truncate text-[11px]", stale ? "text-warn" : "text-muted")}>
            {!module ? "Catalog unavailable" : stale ? "Revalidate changes" : module.name + " · Review"}
          </span>
        </button>
        <Button size="icon" icon={X} disabled={review.isPending} aria-label={"Dismiss " + draft.name}
          title="Dismiss proposal" onClick={() => review.mutate({ id })} />
      </div>;
    })}
    {review.error != null && <p role="alert" className="break-words text-danger">{qError(review.error)}</p>}
  </section>;
}
