import { X } from "lucide-react";
import { Chip } from "../../components/ui/Chip";

export function ScreenFilterChip({ screen, onClear }: { screen: string; onClear: () => void }) {
  return (
    <Chip selected onClick={onClear} aria-label={`Remove filter Screen: ${screen}`} title="Remove filter">
      {`Screen: ${screen}`}
      <X size={11} />
    </Chip>
  );
}
