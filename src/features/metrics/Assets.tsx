import { useState } from "react";
import { ArrowUpRight, FileImage } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { formatBytes } from "../../lib/format";
import { useTraffic } from "../../store/traffic";
import type { Asset, Network } from "./report";
import { assetFilters, filterAssets, imageSize, isImage, isLarge, missingPolicy, policy, resources } from "./resources";

function AssetRow({ asset }: { asset: Asset }) {
  const exchange = useTraffic(s => s.exchanges.get(asset.id));
  const open = useTraffic(s => s.requestSelect);
  const body = exchange?.response?.body;
  const data = isImage(asset) && body?.data_b64;
  const [natural, setNatural] = useState<string>();
  const dimensions = data && (natural ?? imageSize(data, asset.mime));
  const preview = data && !body?.truncated && /^image\/(png|jpeg|webp|gif|avif|bmp)$/.test(asset.mime);
  const type = asset.mime.split("/")[1]?.toUpperCase();
  return (
    <li className="asset-row">
      <div className="flex min-w-0 items-center gap-3">
        {preview ? <img className="size-11 rounded-md bg-surface-2 object-contain" alt="" loading="lazy"
          src={"data:" + asset.mime + ";base64," + data}
          onLoad={e => setNatural(e.currentTarget.naturalWidth + " × " + e.currentTarget.naturalHeight)} /> :
          isImage(asset) && <FileImage aria-label="Preview unavailable" size={22} className="shrink-0 text-muted" />}
        <div className="min-w-0">
          <div className="truncate font-medium" title={asset.path}>{asset.path}</div>
          <div className="truncate text-[12px] text-muted" title={asset.host}>
            {[asset.host, type, dimensions, body?.truncated && "Partial capture"].filter(Boolean).join(" · ")}
          </div>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 text-[12px]">
        {isLarge(asset) && <span className="metric-warning" title="At least 500 KiB per image">Large image</span>}
        {asset.repeated_bytes > 0 && <span className="metric-warning">{formatBytes(asset.repeated_bytes)} repeated</span>}
        <span className={missingPolicy(asset) ? "text-warn" : "text-muted"}>{policy(asset)}</span>
        {asset.revalidated > 0 && <span>304 × {asset.revalidated}</span>}
      </div>
      <div className="tabular-nums">
        <div>{formatBytes(asset.largest)}</div>
        {asset.downloads > 1 && <div className="text-[12px] text-muted">{asset.downloads} downloads · {formatBytes(asset.wire_bytes)}</div>}
      </div>
      {exchange ? <Button size="sm" icon={ArrowUpRight} onClick={() => open(asset.id)}>Open request</Button> :
        <span className="text-[12px] text-muted">Request expired</span>}
    </li>
  );
}

export function Assets({ network }: { network: Network }) {
  const [filter, setFilter] = useState<keyof typeof assetFilters>("all");
  const [limit, setLimit] = useState(40);
  const [search, setSearch] = useState("");
  const totals = resources(network);
  const stats = [
    ["Images", formatBytes(totals.imageBytes)],
    ["Repeated downloads", formatBytes(totals.repeatedBytes)],
    ["GETs with max-age", totals.cacheable + " of " + totals.eligible],
    ["Revalidated · 304", totals.revalidated],
    ["No policy", totals.missing],
  ];
  const rows = filterAssets(network.assets, filter, search);
  if (!network.assets.length) return <p className="text-muted">Capture GET responses to inspect resources and cache policies.</p>;
  return <section aria-label="Assets and cache">
    <dl className="metric-stats">{stats.map(([label,value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
    <div className="mb-3 flex flex-wrap items-center gap-1">
      {(Object.keys(assetFilters) as (keyof typeof assetFilters)[]).map(key =>
        <button key={key} aria-pressed={filter === key} onClick={() => { setFilter(key); setLimit(40); }}
          className="focus-ring rounded-md px-2.5 py-1.5 text-muted hover:text-txt aria-pressed:bg-surface-2 aria-pressed:text-txt">{assetFilters[key].label}</button>)}
      <input type="search" placeholder="Filter resources" aria-label="Filter resources" value={search}
        onChange={e => { setSearch(e.target.value); setLimit(40); }}
        className="focus-ring ml-auto min-w-0 max-w-full rounded-md border border-line bg-transparent px-3 py-1.5" />
    </div>
    <div className="asset-row asset-head text-[12px] text-muted"><span>Resource</span><span>Cache policy</span><span>Largest transfer</span><span /></div>
    <ul className="divide-y divide-line">{rows.slice(0,limit).map(a => <AssetRow key={a.id} asset={a} />)}</ul>
    {rows.length === 0 && <p className="py-4 text-muted">No matching resources.</p>}
    {rows.length > limit && <Button onClick={() => setLimit(limit + 40)}>Show more</Button>}
    <p className="mt-4 max-w-prose text-[12px] leading-5 text-muted">Repeated bytes count identical downloads that could be avoided. Local cache hits never reach the proxy.</p>
  </section>;
}
