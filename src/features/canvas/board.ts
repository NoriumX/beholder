export interface Point { x: number; y: number }
export interface Frame extends Point { width: number; height: number }
export interface Camera extends Point { zoom: number }

export function onScreen(node: Frame, camera: Camera, width: number, height: number) {
  const x = node.x * camera.zoom + camera.x;
  const y = node.y * camera.zoom + camera.y;
  return x < width && y < height && x + node.width * camera.zoom > 0 && y + node.height * camera.zoom > 0;
}

export function extent(items: Frame[]): Frame {
  const x = Math.min(...items.map((n) => n.x));
  const y = Math.min(...items.map((n) => n.y));
  return {
    x, y,
    width: Math.max(...items.map((n) => n.x + n.width)) - x,
    height: Math.max(...items.map((n) => n.y + n.height)) - y,
  };
}

export function fit(items: Frame[], width: number, height: number): Camera {
  if (!items.length || !width || !height) return { x: 0, y: 0, zoom: 1 };
  const box = extent(items);
  const zoom = Math.max(0.05, Math.min(1.25, (width - 80) / box.width, (height - 124) / box.height));
  return {
    zoom,
    x: (width - box.width * zoom) / 2 - box.x * zoom,
    y: (height - 44 - box.height * zoom) / 2 - box.y * zoom,
  };
}

export function scaleAt(camera: Camera, point: Point, factor: number): Camera {
  const zoom = Math.min(3, Math.max(0.05, camera.zoom * factor));
  const ratio = zoom / camera.zoom;
  return {
    x: point.x - (point.x - camera.x) * ratio,
    y: point.y - (point.y - camera.y) * ratio,
    zoom,
  };
}

export function move(node: Point, delta: Point, zoom: number): Point {
  return { x: node.x + delta.x / zoom, y: node.y + delta.y / zoom };
}

export function curve(a: Frame, b: Frame) {
  const right = b.x + b.width / 2 > a.x + a.width / 2;
  const centerA = a.y + a.height / 2;
  const centerB = b.y + b.height / 2;
  const offset = Math.sign(centerB - centerA) * Math.min(18, a.height / 4, b.height / 4, Math.abs(centerB - centerA) / 4);
  const x1 = a.x + (right ? a.width : 0);
  const y1 = centerA + offset;
  const x2 = b.x + (right ? 0 : b.width);
  const y2 = centerB - offset;
  const bend = Math.max(48, Math.abs(x2 - x1) * 0.55) * (right ? 1 : -1);
  return { d: `M${x1} ${y1} C${x1 + bend} ${y1} ${x2 - bend} ${y2} ${x2} ${y2}`, x1, y1, x2, y2 };
}
