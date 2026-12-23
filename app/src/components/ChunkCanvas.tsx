import { useEffect, useRef, useState } from "react";
import { CHUNK_COLORS, cellInfo, type CellInfo } from "../chunks/cells";
import { formatBytes } from "../format";
import type { Job } from "../types";

interface GridMeta {
  cols: number;
  rows: number;
  stepX: number;
  stepY: number;
  cellW: number;
  cellH: number;
  offsetX: number;
  offsetY: number;
}

const FADE_MS = 1400;

function parseHex(hex: string): [number, number, number] {
  const clean = hex.replace("#", "");
  const num = Number.parseInt(clean, 16);
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255];
}

function lerpColor(from: string, to: string, t: number): string {
  const [r1, g1, b1] = parseHex(from);
  const [r2, g2, b2] = parseHex(to);
  const r = Math.round(r1 + (r2 - r1) * t);
  const g = Math.round(g1 + (g2 - g1) * t);
  const b = Math.round(b1 + (b2 - b1) * t);
  return `rgb(${r}, ${g}, ${b})`;
}

export function ChunkCanvas({
  job,
  cells,
  monochrome,
  activeColor = CHUNK_COLORS.active,
  compact = false,
  colorDone,
  onInspect,
}: {
  job: Job;
  cells: number;
  monochrome: boolean;
  activeColor?: string;
  compact?: boolean;
  colorDone?: (index: number) => string | null;
  onInspect?: (cell: CellInfo | null) => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const wrapRef = useRef<HTMLDivElement>(null);
  const gridRef = useRef<GridMeta>({
    cols: 64,
    rows: 16,
    stepX: 10,
    stepY: 10,
    cellW: 8,
    cellH: 8,
    offsetX: 0,
    offsetY: 0,
  });
  const prevDoneRef = useRef<{ jobId: string; cells: number; set: Set<number> }>({
    jobId: "",
    cells: 0,
    set: new Set(),
  });
  const flashRef = useRef<Map<number, number>>(new Map());
  const [tip, setTip] = useState<{ x: number; y: number; cell: CellInfo } | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    const wrap = wrapRef.current;
    if (!canvas || !wrap) return;

    const now = performance.now();
    const isSame = prevDoneRef.current.jobId === job.id && prevDoneRef.current.cells === cells;
    const prevDone = isSame ? prevDoneRef.current.set : new Set<number>();
    if (!isSame) flashRef.current.clear();

    const currentDone = new Set<number>();
    const states = new Array<CellInfo>(cells);
    for (let i = 0; i < cells; i += 1) {
      const info = cellInfo(job, i, cells);
      states[i] = info;
      if (info.state === "done") {
        currentDone.add(i);
        if (isSame && !prevDone.has(i)) {
          flashRef.current.set(i, now);
        }
      }
    }
    prevDoneRef.current = { jobId: job.id, cells, set: currentDone };

    let rafId = 0;

    function draw(ts: number) {
      const rect = canvas!.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      canvas!.width = Math.max(1, Math.floor(rect.width * dpr));
      canvas!.height = Math.max(1, Math.floor(rect.height * dpr));
      const ctx = canvas!.getContext("2d");
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, rect.width, rect.height);

      const gap = compact ? 2 : 2;
      let cols: number;
      let rows: number;
      let cellW: number;
      let cellH: number;

      if (compact) {
        rows = Math.max(4, Math.min(6, Math.round(rect.height / 14)));
        cols = Math.ceil(cells / rows);
        cellW = Math.max(3, (rect.width - (cols - 1) * gap) / cols);
        cellH = Math.max(5, Math.floor((rect.height - (rows - 1) * gap) / rows));
      } else {
        const aspect = rect.width / Math.max(1, rect.height);
        cols = Math.max(16, Math.round(Math.sqrt(cells * aspect)));
        rows = Math.ceil(cells / cols);
        const w = (rect.width - (cols - 1) * gap) / cols;
        const h = (rect.height - (rows - 1) * gap) / rows;
        const size = Math.max(2, Math.floor(Math.min(w, h)));
        cellW = size;
        cellH = size;
      }

      const stepX = cellW + gap;
      const stepY = cellH + gap;
      const offsetX = Math.max(0, Math.floor((rect.width - (cols * stepX - gap)) / 2));
      const offsetY = Math.max(0, Math.floor((rect.height - (rows * stepY - gap)) / 2));
      gridRef.current = { cols, rows, stepX, stepY, cellW, cellH, offsetX, offsetY };

      let stillFading = false;
      const radius = compact ? 1.5 : Math.min(1.5, cellW / 4);

      for (let i = 0; i < cells; i += 1) {
        const info = states[i];
        const c = i % cols;
        const r = Math.floor(i / cols);
        const x = offsetX + c * stepX;
        const y = offsetY + r * stepY;

        let fill: string = CHUNK_COLORS.pending;
        if (info.state === "retry") {
          fill = CHUNK_COLORS.retry;
        } else if (info.state === "active") {
          fill = activeColor;
        } else if (info.state === "done") {
          const target = monochrome ? CHUNK_COLORS.done : colorDone?.(i) || CHUNK_COLORS.done;
          const flashedAt = flashRef.current.get(i);
          if (flashedAt !== undefined) {
            const elapsed = ts - flashedAt;
            if (elapsed < FADE_MS) {
              const t = elapsed / FADE_MS;
              const eased = 1 - (1 - t) * (1 - t);
              fill = lerpColor(CHUNK_COLORS.fresh, target, eased);
              stillFading = true;
            } else {
              flashRef.current.delete(i);
              fill = target;
            }
          } else {
            fill = target;
          }
        }

        ctx.fillStyle = fill;
        ctx.beginPath();
        ctx.roundRect(x, y, cellW, cellH, radius);
        ctx.fill();
      }

      if (stillFading) {
        rafId = window.requestAnimationFrame(draw);
      }
    }

    draw(performance.now());
    const observer = new ResizeObserver(() => draw(performance.now()));
    observer.observe(wrap);
    observer.observe(canvas);
    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  }, [job, cells, monochrome, activeColor, compact, colorDone]);

  function cellAt(clientX: number, clientY: number): number {
    const canvas = canvasRef.current;
    if (!canvas) return -1;
    const rect = canvas.getBoundingClientRect();
    const grid = gridRef.current;
    const x = clientX - rect.left - grid.offsetX;
    const y = clientY - rect.top - grid.offsetY;
    if (x < 0 || y < 0) return -1;
    const col = Math.floor(x / grid.stepX);
    const row = Math.floor(y / grid.stepY);
    if (col >= grid.cols || row >= grid.rows) return -1;
    const localX = x - col * grid.stepX;
    const localY = y - row * grid.stepY;
    if (localX > grid.cellW || localY > grid.cellH) return -1;
    const idx = row * grid.cols + col;
    return idx >= 0 && idx < cells ? idx : -1;
  }

  return (
    <div ref={wrapRef} className={compact ? "matrix-panel compact" : "matrix-panel"}>
      <canvas
        ref={canvasRef}
        className="matrix-canvas"
        onMouseMove={(event) => {
          const idx = cellAt(event.clientX, event.clientY);
          if (idx < 0) {
            setTip(null);
            return;
          }
          setTip({ x: event.clientX + 14, y: event.clientY + 14, cell: cellInfo(job, idx, cells) });
        }}
        onMouseLeave={() => setTip(null)}
        onClick={(event) => {
          const idx = cellAt(event.clientX, event.clientY);
          onInspect?.(idx < 0 ? null : cellInfo(job, idx, cells));
        }}
      />
      {tip && (
        <div className="chunk-tooltip" style={{ left: tip.x, top: tip.y }}>
          <div>Chunk #{String(tip.cell.index).padStart(4, "0")}</div>
          <div className="muted">
            {formatBytes(tip.cell.start)} – {formatBytes(tip.cell.end)}
          </div>
          <div className="accent">
            {tip.cell.state} · {formatBytes(tip.cell.written)} written
          </div>
        </div>
      )}
    </div>
  );
}
