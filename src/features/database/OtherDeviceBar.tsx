import { Button } from "../../components/ui/Button";

export function OtherDeviceBar({ device, chosen, dirty, restarted, onGoBack, onDiscard }: {
  device: string;
  chosen: string | null;
  dirty: boolean;
  restarted?: boolean;
  onGoBack: (() => void) | null;
  onDiscard: () => void;
}) {
  return (
    <div role="status" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-warn/10 px-3 py-2 text-[12px]">
      <span className="mr-auto">
        {dirty ? "These edits are for" : "Still working on"} <strong className="font-semibold">{device}</strong>
        {onGoBack ? "" : restarted ? ", which restarted" : ", which is not connected"}.
        {dirty && chosen && ` ${onGoBack ? "Apply or revert" : "Discard"} them to see ${chosen}.`}
      </span>
      {dirty && (onGoBack
        ? <Button size="sm" onClick={onGoBack}>Back to {device}</Button>
        : <Button size="sm" variant="danger" onClick={onDiscard}>Discard edits</Button>)}
    </div>
  );
}
