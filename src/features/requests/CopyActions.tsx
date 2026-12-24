import { useState } from "react";
import { Check, ChevronDown, ClipboardCopy, Copy, FileJson, Link2, Terminal, TextQuote } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { Menu, type MenuOption } from "../../components/ui/Menu";
import { toast } from "../../components/ui/toast";
import { invoke } from "../../lib/tauri";
import type { HttpExchange } from "../../store/types";

export async function copy(text: string | Promise<string>, onCopied = () => toast("Copied")) {
  try {
    await navigator.clipboard.writeText(typeof text === "string" ? text : await text);
    onCopied();
  } catch {
    toast("Could not copy to the clipboard", "danger");
  }
}

export function CopyButton({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  function showCopied() {
    setCopied(true);
    setTimeout(() => setCopied(false), 1200);
  }

  return (
    <Button
      size="icon"
      title={copied ? "Copied" : label}
      aria-label={label}
      icon={copied ? Check : Copy}
      className={copied ? "shrink-0 text-ok!" : "shrink-0"}
      onClick={() => void copy(text, showCopied)}
    />
  );
}

export function copyItems(ex: HttpExchange): MenuOption[] {
  const request = ex.request.body;
  const response = ex.response?.body;
  return [
    { key: "url", label: "Copy URL", icon: Link2, onSelect: () => void copy(ex.request.url) },
    {
      key: "curl",
      label: "Copy as cURL",
      icon: Terminal,
      onSelect: () => void copy(invoke<string>("format_curl", { exchange: ex })),
    },
    {
      key: "request",
      label: "Copy request body",
      icon: TextQuote,
      disabled: !request?.text || request.is_binary,
      onSelect: () => void copy(request?.text ?? ""),
    },
    {
      key: "response",
      label: "Copy response body",
      icon: FileJson,
      disabled: !response?.text || response.is_binary,
      onSelect: () => void copy(response?.text ?? ""),
    },
  ];
}

export function CopyMenu({ ex }: { ex: HttpExchange }) {
  return (
    <Menu
      items={copyItems(ex)}
      onClose={() => {}}
      trigger={(t) => (
        <Button
          ref={t.ref}
          size="sm"
          icon={ClipboardCopy}
          onClick={t.onClick}
          aria-haspopup={t["aria-haspopup"]}
          aria-expanded={t["aria-expanded"]}
          className="shrink-0 whitespace-nowrap"
        >
          <span className="@max-[380px]/detail:sr-only">Copy</span>
          <ChevronDown size={12} />
        </Button>
      )}
    />
  );
}
