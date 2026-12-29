import type { Asset, Network } from "./report";

export const LARGE_IMAGE = 500 * 1024;
export const isImage = (asset: Asset) => asset.mime.startsWith("image/") && asset.downloads > 0;
export const isLarge = (asset: Asset) => isImage(asset) && asset.largest >= LARGE_IMAGE;
export const missingPolicy = (asset: Asset) => asset.downloads > 0 && asset.policy === "missing";

export const assetFilters = {
  all: { label: "All", matches: () => true },
  images: { label: "Images", matches: isImage },
  large: { label: "Large images", matches: isLarge },
  repeated: { label: "Repeated", matches: (a: Asset) => a.repeated_bytes > 0 },
  missing: { label: "No policy", matches: missingPolicy },
  revalidated: { label: "Revalidated", matches: (a: Asset) => a.revalidated > 0 },
};

export function filterAssets(assets: Asset[], filter: keyof typeof assetFilters = "all", search = "") {
  const needle = search.trim().toLowerCase();
  return assets.filter(a => assetFilters[filter].matches(a) && (a.host + a.path + " " + a.mime).toLowerCase().includes(needle))
    .sort((a,b) => b.largest - a.largest);
}

export function resources(net: Network) {
  const images = net.kinds.find(k => k.kind === "image");
  return {
    imageBytes: images?.wire_bytes ?? 0,
    images: images?.count ?? 0,
    repeatedBytes: net.assets.reduce((sum, a) => sum + a.repeated_bytes, 0),
    missing: net.assets.filter(missingPolicy).length,
    revalidated: net.answers.revalidated,
    cacheable: net.cacheable.part,
    eligible: net.cacheable.of,
    large: net.assets.filter(isLarge).length,
  };
}

export function policy(asset: Asset) {
  if (!asset.downloads) return "304 only";
  if (asset.max_age != null) return "max-age=" + asset.max_age;
  return ({
    missing: "No policy", "no-store": "No storage", validate: "Validator", recheck: "Recheck",
    expires: "Expires", other: "Cache-Control",
  } as Record<string, string>)[asset.policy] ?? "Unknown";
}

export function imageSize(data: string, mime: string) {
  try {
    const raw = atob(data.slice(0, 65536));
    const view = new DataView(Uint8Array.from(raw, c => c.charCodeAt(0)).buffer);
    const size = (width: number, height: number) => width && height ? width + " × " + height : undefined;
    if (mime === "image/png" && raw.slice(1, 4) === "PNG") return size(view.getUint32(16), view.getUint32(20));
    if (mime === "image/gif" && raw.startsWith("GIF")) return size(view.getUint16(6, true), view.getUint16(8, true));
    if (mime === "image/webp" && raw.slice(8, 12) === "WEBP") {
      const tag = raw.slice(12, 16);
      if (tag === "VP8X") return size((view.getUint32(23,true) >>> 8) + 1, (view.getUint32(26,true) >>> 8) + 1);
      if (tag === "VP8 ") return size(view.getUint16(26,true) & 16383, view.getUint16(28,true) & 16383);
      if (tag === "VP8L") return size((view.getUint32(21,true) & 16383) + 1, ((view.getUint32(21,true) >>> 14) & 16383) + 1);
    }
    if (mime === "image/jpeg" && view.getUint16(0) === 0xffd8) {
      for (let i = 2; i < view.byteLength && view.getUint8(i) === 255;) {
        const marker = view.getUint8(i+1);
        if ([192,193,194,195,197,198,199,201,202,203,205,206,207].includes(marker)) return size(view.getUint16(i+7), view.getUint16(i+5));
        i += 2 + view.getUint16(i+2);
      }
    }
  } catch {
    return;
  }
}
