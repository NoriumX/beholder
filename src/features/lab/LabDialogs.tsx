import { useState } from "react";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Input";
import { Modal } from "../../components/ui/Modal";

function DialogShell({
  title,
  onClose,
  onSubmit,
  submitLabel,
  danger,
  disabled,
  children,
}: {
  title: string;
  onClose: () => void;
  onSubmit: () => void;
  submitLabel: string;
  danger?: boolean;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <Modal open onClose={onClose} ariaLabel={title} width={440}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!disabled) onSubmit();
        }}
      >
        <h2 className="border-b border-line px-4 py-3 text-[15px] font-semibold">{title}</h2>
        <div className="flex flex-col gap-3 px-4 py-4">{children}</div>
        <footer className="flex justify-end gap-2 border-t border-line px-4 py-3">
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant={danger ? "danger" : "primary"} disabled={disabled}>
            {submitLabel}
          </Button>
        </footer>
      </form>
    </Modal>
  );
}

const NAME = /^[A-Za-z0-9._-]+$/;

export function NewTestDialog({
  folder,
  onClose,
  onCreate,
}: {
  folder: string;
  onClose: () => void;
  onCreate: (name: string, app: string) => void;
}) {
  const [name, setName] = useState(folder ? `${folder}/` : "");
  const [app, setApp] = useState("");
  const valid = name.split("/").every((part) => NAME.test(part)) && (app === "" || /^[A-Za-z0-9._]+$/.test(app));
  return (
    <DialogShell title="New test" submitLabel="Create" onClose={onClose} onSubmit={() => onCreate(name, app)} disabled={!valid}>
      <Input label="Test path" mono autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="orders/create-order" />
      <Input label="App package (optional)" mono value={app} onChange={(e) => setApp(e.target.value)} placeholder="com.example.app" />
      <p className="break-all font-mono text-[12px] text-muted">.argent/e2e/{name || "name"}.yaml</p>
    </DialogShell>
  );
}

export function NewEnvironmentDialog({
  appHint,
  onClose,
  onCreate,
}: {
  appHint: string;
  onClose: () => void;
  onCreate: (name: string, app: string) => void;
}) {
  const [name, setName] = useState("");
  const [app, setApp] = useState(appHint);
  const valid = /^[A-Za-z0-9_][A-Za-z0-9_-]*$/.test(name) && /^[A-Za-z0-9._]+$/.test(app);
  return (
    <DialogShell title="New environment" submitLabel="Create" onClose={onClose} onSubmit={() => onCreate(name, app)} disabled={!valid}>
      <Input label="Name" mono autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="shop-qa-mx" />
      <Input label="App package" mono value={app} onChange={(e) => setApp(e.target.value)} placeholder="com.example.app" />
      <p className="break-all font-mono text-[12px] text-muted">environments/{name || "name"}.toml</p>
    </DialogShell>
  );
}

export function NewSuiteDialog({ onClose, onCreate }: { onClose: () => void; onCreate: (name: string) => void }) {
  const [name, setName] = useState("");
  const valid = /^[A-Za-z0-9_][A-Za-z0-9_-]*$/.test(name);
  return (
    <DialogShell title="New suite" submitLabel="Create" onClose={onClose} onSubmit={() => onCreate(name)} disabled={!valid}>
      <Input label="Name" mono autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="orders-regression" />
      <p className="break-all font-mono text-[12px] text-muted">suites/{name || "name"}.toml</p>
    </DialogShell>
  );
}

export function ConfirmDialog({
  title,
  message,
  confirmLabel,
  onClose,
  onConfirm,
}: {
  title: string;
  message: string;
  confirmLabel: string;
  onClose: () => void;
  onConfirm: () => void;
}) {
  return (
    <DialogShell title={title} submitLabel={confirmLabel} danger onClose={onClose} onSubmit={onConfirm}>
      <p className="text-[12px] text-txt/90">{message}</p>
    </DialogShell>
  );
}
