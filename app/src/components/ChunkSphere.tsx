import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { CHUNK_COLORS, cellInfo, type CellInfo } from "../chunks/cells";
import { formatBytes, percent } from "../format";
import type { Job } from "../types";

const FADE_MS = 1400;

function parseHex(hex: string): THREE.Color {
  return new THREE.Color(hex);
}

function spherePoints(count: number): THREE.Vector3[] {
  if (count <= 1) return [new THREE.Vector3(0, 1, 0)];
  const rings = Math.max(16, Math.round(Math.sqrt(count) * 1.15));
  const weights = Array.from({ length: rings }, (_, ring) => {
    const phi = (ring / (rings - 1)) * Math.PI;
    return Math.max(0.18, Math.sin(phi));
  });
  const weightSum = weights.reduce((sum, weight) => sum + weight, 0);
  const points: THREE.Vector3[] = [];
  let assigned = 0;
  for (let ring = 0; ring < rings; ring += 1) {
    const left = count - assigned;
    const slots =
      ring === rings - 1
        ? left
        : Math.max(1, Math.min(left - (rings - ring - 1), Math.round((weights[ring] / weightSum) * count)));
    assigned += slots;
    const phi = (ring / (rings - 1)) * Math.PI;
    const y = Math.cos(phi);
    const radius = Math.sin(phi);
    const twist = ring * 0.42;
    for (let i = 0; i < slots; i += 1) {
      const theta = (i / slots) * Math.PI * 2 + twist;
      points.push(new THREE.Vector3(Math.cos(theta) * radius, y, Math.sin(theta) * radius));
    }
  }
  return points;
}

function dotTexture(): THREE.CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const glow = ctx.createRadialGradient(32, 32, 2, 32, 32, 30);
    glow.addColorStop(0, "rgba(255,255,255,1)");
    glow.addColorStop(0.45, "rgba(255,255,255,0.92)");
    glow.addColorStop(1, "rgba(255,255,255,0)");
    ctx.fillStyle = glow;
    ctx.fillRect(0, 0, 64, 64);
  }
  const texture = new THREE.CanvasTexture(canvas);
  texture.needsUpdate = true;
  return texture;
}

function flowerPoints(count: number): THREE.Vector3[] {
  const petals = 8;
  const points: THREE.Vector3[] = [];
  const centerCount = Math.max(24, Math.round(count * 0.1));
  for (let i = 0; i < centerCount; i += 1) {
    const t = (i + 0.5) / centerCount;
    const angle = i * 2.399963;
    const radius = Math.sqrt(t) * 0.2;
    points.push(new THREE.Vector3(Math.cos(angle) * radius, 0.1 + (1 - t) * 0.08, Math.sin(angle) * radius));
  }
  const petalCount = count - centerCount;
  const cols = Math.max(5, Math.round(Math.sqrt((petalCount / petals) * 0.85)));
  for (let i = 0; i < petalCount; i += 1) {
    const petal = i % petals;
    const local = Math.floor(i / petals);
    const rows = Math.max(1, Math.ceil(Math.ceil(petalCount / petals) / cols));
    const row = Math.min(rows - 1, Math.floor(local / cols));
    const col = local % cols;
    const along = (row + 0.5) / rows;
    const across = cols === 1 ? 0 : (col / (cols - 1)) * 2 - 1;
    const inner = petal % 2 === 1;
    const reach = inner ? 0.62 : 1;
    const halfWidth = Math.sin(along * Math.PI) * (inner ? 0.2 : 0.28);
    if (Math.abs(across) > 1) {
      points.push(new THREE.Vector3(0, 0.08, 0));
      continue;
    }
    const angle = (petal / petals) * Math.PI * 2 + (inner ? Math.PI / petals : 0);
    const radial = (0.18 + along * 0.86) * reach;
    const side = across * halfWidth;
    const x = Math.cos(angle) * radial + Math.cos(angle + Math.PI / 2) * side;
    const z = Math.sin(angle) * radial + Math.sin(angle + Math.PI / 2) * side;
    const y = 0.04 + Math.sin(along * Math.PI) * (inner ? 0.16 : 0.28) - along * 0.04 + (1 - Math.abs(across)) * 0.04;
    points.push(new THREE.Vector3(x, y, z));
  }
  return points;
}

function fitCamera(camera: THREE.PerspectiveCamera, width: number, height: number) {
  const aspect = width / Math.max(height, 1);
  camera.aspect = aspect;
  const vFov = THREE.MathUtils.degToRad(camera.fov);
  const hFov = 2 * Math.atan(Math.tan(vFov / 2) * aspect);
  const radius = 1.38;
  camera.position.z = radius / Math.tan(Math.min(vFov, hFov) / 2);
  camera.updateProjectionMatrix();
}

export function ChunkSphere({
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
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const canvasApi = useRef<{
    localHover: (x: number, y: number) => THREE.Vector3 | null;
    pick: (x: number, y: number) => number;
  } | null>(null);
  const jobRef = useRef(job);
  const lookRef = useRef({ monochrome, activeColor, colorDone });
  const hoverRef = useRef<THREE.Vector3 | null>(null);
  const yawRef = useRef(0.55);
  const pitchRef = useRef(-0.18);
  const bloomPitchRef = useRef(false);
  const spinRef = useRef(true);
  const dragRef = useRef<{ x: number; y: number; yaw: number; pitch: number } | null>(null);
  const movedRef = useRef(false);
  const flashRef = useRef<Map<number, number>>(new Map());
  const prevDoneRef = useRef<{ jobId: string; cells: number; set: Set<number> }>({
    jobId: "",
    cells: 0,
    set: new Set(),
  });
  const [tip, setTip] = useState<{ x: number; y: number; cell: CellInfo } | null>(null);

  jobRef.current = job;
  lookRef.current = { monochrome, activeColor, colorDone };

  useEffect(() => {
    const wrap = wrapRef.current;
    const canvas = canvasRef.current;
    if (!wrap || !canvas) return;

    const bases = spherePoints(cells);
    const blooms = flowerPoints(cells);
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(34, 1, 0.1, 40);
    const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: "high-performance" });
    renderer.setClearColor(0x000000, 0);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));

    const geometry = new THREE.BufferGeometry();
    const positions = new Float32Array(cells * 3);
    const colors = new Float32Array(cells * 3);
    geometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
    geometry.setAttribute("color", new THREE.BufferAttribute(colors, 3));

    const texture = dotTexture();
    const material = new THREE.PointsMaterial({
      size: compact ? 0.07 : cells > 4096 ? 0.042 : cells > 1024 ? 0.05 : 0.062,
      map: texture,
      vertexColors: true,
      transparent: true,
      alphaTest: 0.06,
      depthWrite: false,
      sizeAttenuation: true,
    });
    const points = new THREE.Points(geometry, material);
    const group = new THREE.Group();
    group.add(points);
    scene.add(group);

    const hitSphere = new THREE.Mesh(
      new THREE.SphereGeometry(1.28, 28, 18),
      new THREE.MeshBasicMaterial({ visible: false }),
    );
    group.add(hitSphere);

    const raycaster = new THREE.Raycaster();
    const pointer = new THREE.Vector2();
    const pending = parseHex("#3a3a42");
    const done = parseHex(CHUNK_COLORS.done);
    const fresh = parseHex(CHUNK_COLORS.fresh);
    const retry = parseHex(CHUNK_COLORS.retry);
    const scratch = new THREE.Color();
    const scratchPoint = new THREE.Vector3();
    const hoverSmooth = new THREE.Vector3(0, 1, 0);
    let ripple = 0;
    let bloom = jobRef.current.state === "completed" ? 1 : 0;
    let sizedW = 0;
    let sizedH = 0;

    function measure() {
      const rect = canvas!.getBoundingClientRect();
      const width = Math.round(rect.width);
      const height = Math.round(rect.height);
      return { width, height };
    }

    function resize() {
      const { width, height } = measure();
      if (width < 8 || height < 8) return false;
      if (width === sizedW && height === sizedH) return true;
      sizedW = width;
      sizedH = height;
      fitCamera(camera, width, height);
      renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
      renderer.setSize(width, height, false);
      return true;
    }

    function localHover(clientX: number, clientY: number): THREE.Vector3 | null {
      const rect = canvas!.getBoundingClientRect();
      if (rect.width < 8 || rect.height < 8) return null;
      pointer.x = ((clientX - rect.left) / rect.width) * 2 - 1;
      pointer.y = -((clientY - rect.top) / rect.height) * 2 + 1;
      raycaster.setFromCamera(pointer, camera);
      const hit = raycaster.intersectObject(hitSphere, false)[0];
      if (!hit) return null;
      return group.worldToLocal(hit.point.clone()).normalize();
    }

    const api = {
      localHover,
      pick(clientX: number, clientY: number): number {
        const rect = canvas!.getBoundingClientRect();
        if (rect.width < 8 || rect.height < 8) return -1;
        pointer.x = ((clientX - rect.left) / rect.width) * 2 - 1;
        pointer.y = -((clientY - rect.top) / rect.height) * 2 + 1;
        raycaster.setFromCamera(pointer, camera);
        raycaster.params.Points = { threshold: compact ? 0.05 : 0.034 };
        const hits = raycaster.intersectObject(points, false);
        const front = hits.find((hit) => hit.index !== undefined);
        return front?.index ?? -1;
      },
    };
    canvasApi.current = api;

    let frame = 0;
    let last = performance.now();
    const started = performance.now();

    function draw(now: number) {
      resize();
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      const t = (now - started) / 1000;
      if (spinRef.current && !dragRef.current) yawRef.current += dt * (compact ? 0.18 : 0.12);
      const bloomTarget = jobRef.current.state === "completed" ? 1 : 0;
      bloom += (bloomTarget - bloom) * Math.min(1, dt * 2.4);
      const bloomEase = bloom * bloom * (3 - 2 * bloom);
      if (!dragRef.current && bloomEase > 0.02) {
        const openPitch = -0.92;
        pitchRef.current += (openPitch - pitchRef.current) * Math.min(1, dt * 2.2) * bloomEase;
        bloomPitchRef.current = true;
      } else if (!dragRef.current && bloomPitchRef.current && bloomEase < 0.02) {
        pitchRef.current += (-0.18 - pitchRef.current) * Math.min(1, dt * 2.2);
        if (Math.abs(pitchRef.current + 0.18) < 0.01) bloomPitchRef.current = false;
      }
      group.rotation.y = yawRef.current;
      group.rotation.x = pitchRef.current;

      const hover = hoverRef.current;
      ripple += ((hover ? 1 : 0) - ripple) * Math.min(1, dt * 5.5);
      if (hover) {
        hoverSmooth.lerp(hover, Math.min(1, dt * 8));
        if (hoverSmooth.lengthSq() > 0.0001) hoverSmooth.normalize();
      }

      done.copy(parseHex(CHUNK_COLORS.done));
      fresh.copy(parseHex(CHUNK_COLORS.fresh));

      const current = jobRef.current;
      const look = lookRef.current;
      const isSame = prevDoneRef.current.jobId === current.id && prevDoneRef.current.cells === cells;
      const prevDone = isSame ? prevDoneRef.current.set : new Set<number>();
      if (!isSame) flashRef.current.clear();
      const currentDone = new Set<number>();
      const active = parseHex(look.activeColor);
      const hx = hoverSmooth.x;
      const hy = hoverSmooth.y;
      const hz = hoverSmooth.z;

      for (let i = 0; i < cells; i += 1) {
        const sphere = bases[i] ?? bases[bases.length - 1];
        const flower = blooms[i] ?? blooms[blooms.length - 1];
        const base = scratchPoint.copy(sphere).lerp(flower, bloomEase);
        const info = cellInfo(current, i, cells);
        if (info.state === "done") {
          currentDone.add(i);
          if (isSame && !prevDone.has(i)) flashRef.current.set(i, now);
        }

        const bx = base.x;
        const by = base.y;
        const bz = base.z;
        let px = bx;
        let py = by;
        let pz = bz;
        if (ripple > 0.01) {
          const d = Math.acos(THREE.MathUtils.clamp(bx * hx + by * hy + bz * hz, -1, 1));
          const falloff = Math.exp(-d * 2.15);
          const wave = Math.sin(d * 15 - t * 7.2) * falloff;
          const swell = Math.cos(d * 9 - t * 4.4) * falloff;
          const radial = 1 + (wave * 0.2 + swell * 0.06) * ripple;
          let tx = by * hz - bz * hy;
          let ty = bz * hx - bx * hz;
          let tz = bx * hy - by * hx;
          const tl = Math.hypot(tx, ty, tz) || 1;
          const slide = wave * 0.09 * ripple;
          px = bx * radial + (tx / tl) * slide;
          py = by * radial + (ty / tl) * slide;
          pz = bz * radial + (tz / tl) * slide;
        }
        positions[i * 3] = px;
        positions[i * 3 + 1] = py;
        positions[i * 3 + 2] = pz;

        if (info.state === "retry") scratch.copy(retry);
        else if (info.state === "active") scratch.copy(active);
        else if (info.state === "done") {
          const targetHex = look.monochrome ? CHUNK_COLORS.done : look.colorDone?.(i) || CHUNK_COLORS.done;
          scratch.copy(targetHex === CHUNK_COLORS.done ? done : parseHex(targetHex));
          const flashedAt = flashRef.current.get(i);
          if (flashedAt !== undefined) {
            const elapsed = now - flashedAt;
            if (elapsed < FADE_MS) scratch.copy(fresh).lerp(scratch, 1 - (1 - elapsed / FADE_MS) ** 2);
            else flashRef.current.delete(i);
          }
        } else scratch.copy(pending);

        colors[i * 3] = scratch.r;
        colors[i * 3 + 1] = scratch.g;
        colors[i * 3 + 2] = scratch.b;
      }
      prevDoneRef.current = { jobId: current.id, cells, set: currentDone };
      geometry.attributes.position.needsUpdate = true;
      geometry.attributes.color.needsUpdate = true;
      if (sizedW >= 8 && sizedH >= 8) renderer.render(scene, camera);
      frame = window.requestAnimationFrame(draw);
    }

    const observer = new ResizeObserver(() => {
      sizedW = 0;
      sizedH = 0;
      resize();
    });
    observer.observe(wrap);
    observer.observe(canvas);
    resize();
    frame = window.requestAnimationFrame(draw);

    return () => {
      window.cancelAnimationFrame(frame);
      observer.disconnect();
      canvasApi.current = null;
      geometry.dispose();
      material.dispose();
      texture.dispose();
      hitSphere.geometry.dispose();
      (hitSphere.material as THREE.Material).dispose();
      renderer.dispose();
    };
  }, [cells, compact]);

  return (
    <div ref={wrapRef} className={compact ? "sphere-stage compact" : "sphere-stage"}>
      <canvas
        ref={canvasRef}
        className="sphere-canvas"
        onPointerDown={(event) => {
          event.currentTarget.setPointerCapture(event.pointerId);
          dragRef.current = {
            x: event.clientX,
            y: event.clientY,
            yaw: yawRef.current,
            pitch: pitchRef.current,
          };
          movedRef.current = false;
          spinRef.current = false;
        }}
        onPointerMove={(event) => {
          const drag = dragRef.current;
          if (drag) {
            const dx = event.clientX - drag.x;
            const dy = event.clientY - drag.y;
            if (Math.hypot(dx, dy) > 3) movedRef.current = true;
            yawRef.current = drag.yaw + dx * 0.008;
            pitchRef.current = Math.max(-1.05, Math.min(1.05, drag.pitch + dy * 0.008));
            hoverRef.current = null;
            setTip(null);
            return;
          }
          hoverRef.current = canvasApi.current?.localHover(event.clientX, event.clientY) ?? null;
          const index = canvasApi.current?.pick(event.clientX, event.clientY) ?? -1;
          if (index < 0) {
            setTip(null);
            return;
          }
          setTip({ x: event.clientX + 14, y: event.clientY + 14, cell: cellInfo(job, index, cells) });
        }}
        onPointerUp={(event) => {
          const dragged = movedRef.current;
          dragRef.current = null;
          window.setTimeout(() => {
            if (!dragRef.current) spinRef.current = true;
          }, 900);
          if (dragged) return;
          const index = canvasApi.current?.pick(event.clientX, event.clientY) ?? -1;
          onInspect?.(index < 0 ? null : cellInfo(job, index, cells));
        }}
        onPointerLeave={() => {
          hoverRef.current = null;
          if (!dragRef.current) setTip(null);
        }}
      />
      {!compact && (
        <div className="sphere-caption">
          <span>{Math.round(percent(job))}%</span>
          <span className="faint">{job.state === "completed" ? "Complete" : "Move across the sphere"}</span>
        </div>
      )}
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
