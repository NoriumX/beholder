import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { loadDbLayout, saveDbLayout } from "../../lib/prefs";
import { usePaneResize } from "../../lib/usePaneResize";
import { clampPaneWidth } from "../../lib/pane";
import {
  DBS_WIDTH_BOUNDS,
  clampDockHeight,
  defaultDockHeight,
  type DbLayout,
} from "./layout";

export function useDbLayout(viewerReady: boolean) {
  const [layout, setLayout] = useState<DbLayout>(loadDbLayout);
  const columnRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    saveDbLayout(layout);
  }, [layout]);

  const dbsResize = usePaneResize({
    grow: "right",
    getSize: () => layout.dbsWidth,
    clamp: (w) => clampPaneWidth(w, DBS_WIDTH_BOUNDS),
    onResized: (w) => setLayout((l) => ({ ...l, dbsWidth: w })),
  });
  const containerHeight = () => columnRef.current?.clientHeight ?? 600;
  const dockResize = usePaneResize({
    grow: "down",
    getSize: () => layout.sqlDockHeight ?? defaultDockHeight(containerHeight()),
    clamp: (h) => clampDockHeight(h, containerHeight()),
    onResized: (h) => setLayout((l) => ({ ...l, sqlDockHeight: h })),
  });
  const dockHeight = clampDockHeight(
    layout.sqlDockHeight ?? defaultDockHeight(containerHeight()),
    containerHeight(),
  );

  useLayoutEffect(() => {
    if (columnRef.current == null || layout.sqlDockHeight == null) return;
    const clamped = clampDockHeight(layout.sqlDockHeight, containerHeight());
    if (clamped !== layout.sqlDockHeight) {
      setLayout((l) => ({ ...l, sqlDockHeight: clamped }));
    }
  }, [layout.sqlDockHeight, viewerReady]);

  return { layout, setLayout, columnRef, dbsResize, dockResize, dockHeight };
}
