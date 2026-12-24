import { useRef, useState } from "react";
import { FolderOpen, Import } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { toast } from "../../components/ui/toast";
import { invoke, isTauri } from "../../lib/tauri";
import { imageReferences, parseCrawl, type Crawl, type CrawlFiles } from "./crawl";

async function localFiles(files: File[]) {
  const json = files.find((f) => f.name === "crawl.json" && f.webkitRelativePath.split("/").length <= 2)
    ?? (files.length === 1 ? files[0] : null);
  if (!json) throw new Error("Choose the folder containing crawl.json.");
  if (json.size > 16 * 1024 * 1024) throw new Error("The crawl exceeds the 16 MiB limit.");
  const document = JSON.parse(await json.text());
  const crawl = parseCrawl({ document, images: {} });
  const needed = imageReferences(crawl);
  let remaining = 32 * 1024 * 1024;
  for (const file of files) {
    const path = file.webkitRelativePath.split("/").slice(1).join("/");
    if (!needed.has(path) || !/^(screens|sweep)\/.+\.png$/.test(path) || file.size > Math.min(remaining, 8 * 1024 * 1024)) continue;
    const data = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onerror = () => reject(reader.error);
      reader.onload = () => resolve(String(reader.result));
      reader.readAsDataURL(file);
    });
    if (data.startsWith("data:image/png;base64,iVBORw0KGgo")) {
      remaining -= file.size;
      crawl.images.set(path, data);
    }
  }
  return crawl;
}

export function CrawlImport({ onImport }: { onImport: (crawl: Crawl) => void }) {
  const [busy, setBusy] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);

  async function read(files?: File[]) {
    setBusy(true);
    try {
      if (files) onImport(await localFiles(files));
      else {
        const data = await invoke<CrawlFiles | null>("screenmap_import_crawl");
        if (data) onImport(parseCrawl(data));
      }
    } catch (error) {
      toast(`Could not import crawl: ${String(error)}`, "danger");
    } finally {
      setBusy(false);
    }
  }
  function choose(input: HTMLInputElement) {
    if (input.files?.length) void read(Array.from(input.files));
    input.value = "";
  }

  return <>
    <Button variant="subtle" icon={Import} disabled={busy} title="Choose an apksim crawl.json file"
      onClick={() => isTauri ? void read() : file.current?.click()}>{busy ? "Importing…" : "Import crawl.json"}</Button>
    {!isTauri && <>
      <input hidden ref={file} type="file" accept=".json" onChange={(e) => choose(e.currentTarget)} />
      <input hidden ref={folder} type="file" {...{ webkitdirectory: "" }} onChange={(e) => choose(e.currentTarget)} />
      <Button icon={FolderOpen} disabled={busy} title="Include local screenshots and sweep evidence"
        onClick={() => folder.current?.click()}>Import folder</Button>
    </>}
  </>;
}
