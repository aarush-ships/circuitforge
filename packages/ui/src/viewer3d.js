/**
 * Real WebGL2 PBR 3D PCB & Parametric Enclosure Viewer built with Three.js (`MIT`)
 * and `three-mesh-bvh` (`MIT`).
 * Features:
 * - True Z-buffer depth sorting and PBR directional + hemisphere lighting
 * - Consistent bottom-left board origin (X right, Y forward/up in board plane, Z thickness up)
 * - Real bottom-layer components & traces facing downward beneath PCB
 * - Full rotation `c.rot`, real copper pads, vias with bores, and scaled NPTH mounting holes
 * - Pointer Events supporting 1-finger orbit, 2-finger pan + pinch zoom, wheel zoom, right-click pan
 * - Explicit honest error state if WebGL2 is unavailable (zero fake 2D painter fallback)
 */
import * as THREE from "three";
import { acceleratedRaycast } from "three-mesh-bvh";

THREE.Mesh.prototype.raycast = acceleratedRaycast;

export class CircuitViewer3D {
  constructor(canvas, onFpsSample) {
    this.canvas = canvas;
    this.onFpsSample = onFpsSample || (() => {});
    this.supported = false;
    this.error = null;
    this.sceneData = null;
    this.layers = { front: true, back: true, enclosure: true };
    this.encOverride = { wall: 2.0, clearance: 1.5, explode: 10 };
    this.isLight = false;

    this.camState = { theta: -0.68, phi: 0.80, radius: 156, panX: 0, panY: -2 };
    this.pointers = new Map();
    this.prevPinchDist = null;
    this.prevMid = null;
    this.frameCount = 0;
    this.lastFpsTs = performance.now();

    try {
      this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: false, powerPreference: "high-performance" });
      if (!this.renderer.capabilities.isWebGL2) {
        throw new Error("WebGL2 context unavailable");
      }
      this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
      this.scene = new THREE.Scene();
      this.camera = new THREE.PerspectiveCamera(38, 1, 0.5, 1000);
      this.rootGroup = new THREE.Group();
      this.scene.add(this.rootGroup);

      // PBR Studio Lighting
      const hemi = new THREE.HemisphereLight(0xf5f3ee, 0x24282e, 1.0);
      const key = new THREE.DirectionalLight(0xffffff, 1.4);
      key.position.set(60, 110, 75);
      const rim = new THREE.DirectionalLight(0xd6b66f, 0.55);
      rim.position.set(-70, 35, -60);
      this.scene.add(hemi, key, rim);

      this.supported = true;
      this.bindPointerEvents();
      this.updateCamera();
      this.startLoop();
    } catch (err) {
      this.supported = false;
      this.error = String(err && err.message ? err.message : err);
    }
  }

  disposeGroup(group) {
    while (group.children.length > 0) {
      const child = group.children.pop();
      if (child.children && child.children.length > 0) this.disposeGroup(child);
      if (child.geometry) child.geometry.dispose();
      if (child.material) {
        if (Array.isArray(child.material)) child.material.forEach((m) => m.dispose());
        else child.material.dispose();
      }
    }
  }

  addEdges(mesh, color, opacity = 0.45) {
    const edges = new THREE.EdgesGeometry(mesh.geometry);
    const mat = new THREE.LineBasicMaterial({ color, transparent: opacity < 1, opacity });
    mesh.add(new THREE.LineSegments(edges, mat));
  }

  setTheme(isLight) {
    this.isLight = isLight;
    if (!this.supported) return;
    this.scene.background = new THREE.Color(isLight ? 0xf5f3ee : 0x111214);
    this.rebuild();
  }

  setLayers(layers) {
    this.layers = layers;
    this.rebuild();
  }

  setEnclosure(encOverride) {
    this.encOverride = encOverride;
    this.rebuild();
  }

  resetCamera() {
    this.camState = { theta: -0.68, phi: 0.80, radius: 156, panX: 0, panY: -2 };
    this.updateCamera();
  }

  setSceneData(data) {
    this.sceneData = data;
    this.rebuild();
  }

  resize(width, height) {
    if (!this.supported || width <= 0 || height <= 0) return;
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();
    this.renderer.setSize(width, height, false);
  }

  updateCamera() {
    if (!this.supported) return;
    const { theta, phi, radius, panX, panY } = this.camState;
    const clampedPhi = Math.max(0.12, Math.min(Math.PI - 0.12, phi));
    this.camState.phi = clampedPhi;
    const x = panX + radius * Math.sin(clampedPhi) * Math.sin(theta);
    const y = radius * Math.cos(clampedPhi);
    const z = panY + radius * Math.sin(clampedPhi) * Math.cos(theta);
    this.camera.position.set(x, y, z);
    this.camera.lookAt(panX, 0, panY);
  }

  rebuild() {
    if (!this.supported) return;
    this.disposeGroup(this.rootGroup);
    if (!this.sceneData || !this.sceneData.board) return;

    const b = this.sceneData.board;
    const hw = b.w / 2;
    const hh = b.h / 2;
    // Map PCB (x right, y up from bottom-left, z up) into Three.js (X = x-hw, Y = z, Z = hh-y)
    const tx = (x) => x - hw;
    const tz = (y) => hh - y;

    // 1. Subtle board-plane grid helper
    const gridColor = this.isLight ? 0xc8c3b7 : 0x2c3138;
    const grid = new THREE.GridHelper(Math.max(b.w, b.h) * 2.2, 24, gridColor, gridColor);
    const gridMats = Array.isArray(grid.material) ? grid.material : [grid.material];
    gridMats.forEach((m) => {
      m.transparent = true;
      m.opacity = this.isLight ? 0.55 : 0.45;
    });
    grid.position.y = -this.encOverride.explode - 10;
    this.rootGroup.add(grid);

    // 2. PCB Substrate (FR-4 matte olive solder mask with subtle ENIG edge highlight)
    const boardGeo = new THREE.BoxGeometry(b.w, b.thickness, b.h);
    const boardMat = new THREE.MeshStandardMaterial({
      color: 0x1e2d24,
      roughness: 0.62,
      metalness: 0.08,
    });
    const boardMesh = new THREE.Mesh(boardGeo, boardMat);
    boardMesh.position.set(0, b.thickness / 2, 0);
    this.addEdges(boardMesh, 0xd6b66f, 0.55);
    this.rootGroup.add(boardMesh);

    // 3. Real NPTH Mounting Holes (annular ring top + bottom + dark bore)
    const goldMat = new THREE.MeshStandardMaterial({ color: 0xd6b66f, metalness: 0.78, roughness: 0.28 });
    const boreMat = new THREE.MeshStandardMaterial({ color: this.isLight ? 0xebe7de : 0x111214, roughness: 0.95 });
    (this.sceneData.mountingHoles || []).forEach((m) => {
      const outerR = Math.max(m.drill / 2 + 0.6, (m.pad || m.drill + 1.2) / 2);
      const innerR = m.drill / 2;
      const ringGeo = new THREE.RingGeometry(innerR, outerR, 28);
      const ringTop = new THREE.Mesh(ringGeo, goldMat);
      ringTop.rotation.x = -Math.PI / 2;
      ringTop.position.set(tx(m.x), b.thickness + 0.03, tz(m.y));
      this.rootGroup.add(ringTop);
      const ringBot = new THREE.Mesh(ringGeo.clone(), goldMat);
      ringBot.rotation.x = Math.PI / 2;
      ringBot.position.set(tx(m.x), -0.03, tz(m.y));
      this.rootGroup.add(ringBot);
      const cyl = new THREE.Mesh(new THREE.CylinderGeometry(innerR, innerR, b.thickness + 0.08, 24), boreMat);
      cyl.position.set(tx(m.x), b.thickness / 2, tz(m.y));
      this.rootGroup.add(cyl);
    });

    // 4. Vias (real copper pad ring + through bore)
    (this.sceneData.vias || []).forEach((v) => {
      const padGeo = new THREE.CylinderGeometry(v.pad / 2, v.pad / 2, b.thickness + 0.06, 20);
      const padMesh = new THREE.Mesh(padGeo, goldMat);
      padMesh.position.set(tx(v.x), b.thickness / 2, tz(v.y));
      this.rootGroup.add(padMesh);
      const drillMesh = new THREE.Mesh(
        new THREE.CylinderGeometry(v.drill / 2, v.drill / 2, b.thickness + 0.1, 16),
        boreMat
      );
      drillMesh.position.set(tx(v.x), b.thickness / 2, tz(v.y));
      this.rootGroup.add(drillMesh);
    });

    // 5. Copper Traces (F.Cu top, B.Cu bottom, inner translucent)
    const fCuMat = new THREE.MeshStandardMaterial({ color: 0xd6b66f, metalness: 0.72, roughness: 0.32 });
    const bCuMat = new THREE.MeshStandardMaterial({ color: 0x6ea88b, metalness: 0.6, roughness: 0.42 });
    (this.sceneData.traces || []).forEach((t) => {
      if (t.layer === "F.Cu" && !this.layers.front) return;
      if (t.layer === "B.Cu" && !this.layers.back) return;
      const dx = t.x2 - t.x1;
      const dy = t.y2 - t.y1;
      const len = Math.hypot(dx, dy);
      if (len <= 0.001) return;
      const angle = Math.atan2(dy, dx);
      const isBot = t.layer === "B.Cu";
      const yPos = isBot ? -0.04 : t.layer === "F.Cu" ? b.thickness + 0.04 : b.thickness * 0.5;
      const traceMesh = new THREE.Mesh(
        new THREE.BoxGeometry(len, 0.06, Math.max(0.18, t.width)),
        isBot ? bCuMat : fCuMat
      );
      traceMesh.position.set(tx((t.x1 + t.x2) / 2), yPos, tz((t.y1 + t.y2) / 2));
      traceMesh.rotation.y = angle;
      this.rootGroup.add(traceMesh);
    });

    // 6. Components (top & bottom faces, rotation applied, pads + crisp hairline edges)
    (this.sceneData.components || []).forEach((c) => {
      const isBot = c.layer === "bottom";
      if (!isBot && !this.layers.front) return;
      if (isBot && !this.layers.back) return;

      const isMetal = c.kind === "Connector" || c.part.toUpperCase().includes("ESP32");
      const isLed = c.kind === "LED";
      const mat = new THREE.MeshStandardMaterial({
        color: isLed ? 0x6f966e : isMetal ? 0x868c94 : 0x262a31,
        metalness: isMetal ? 0.78 : 0.15,
        roughness: isMetal ? 0.28 : 0.58,
      });
      const bodyGeo = new THREE.BoxGeometry(c.w, c.h, c.d);
      const body = new THREE.Mesh(bodyGeo, mat);
      const cy = isBot ? -c.h / 2 : b.thickness + c.h / 2;
      body.position.set(tx(c.x), cy, tz(c.y));
      body.rotation.y = (c.rot * Math.PI) / 180;
      this.addEdges(body, isMetal ? 0xc2c6cc : isLed ? 0xd6b66f : 0x8c6d4e, 0.5);
      this.rootGroup.add(body);

      // Pads
      (c.pads || []).forEach((p) => {
        const padMesh = new THREE.Mesh(
          new THREE.BoxGeometry(p.w, 0.05, p.h),
          isBot ? bCuMat : goldMat
        );
        padMesh.position.set(tx(p.x), isBot ? -0.025 : b.thickness + 0.025, tz(p.y));
        this.rootGroup.add(padMesh);
      });
    });

    // 7. Parametric Hollow Enclosure Shell (floor + 4 walls matching cf-cad + hairline edges)
    if (this.layers.enclosure && this.sceneData.enclosure && this.sceneData.enclosure.enabled) {
      const cl = this.encOverride.clearance;
      const wall = this.encOverride.wall;
      const encH = this.sceneData.enclosure.height || 14.0;
      const outerW = b.w + 2 * (cl + wall);
      const outerD = b.h + 2 * (cl + wall);
      const dropY = -this.encOverride.explode - cl - wall;
      const encMat = new THREE.MeshStandardMaterial({
        color: this.isLight ? 0x4b6a4d : 0xd9dad6,
        transparent: true,
        opacity: this.isLight ? 0.22 : 0.18,
        roughness: 0.35,
        metalness: 0.05,
        depthWrite: false,
      });
      const edgeColor = this.isLight ? 0x355436 : 0xb4b6b0;
      const addPart = (px, py, pz, sx, sy, sz) => {
        const m = new THREE.Mesh(new THREE.BoxGeometry(sx, sy, sz), encMat);
        m.position.set(px, py, pz);
        this.addEdges(m, edgeColor, this.isLight ? 0.45 : 0.32);
        this.rootGroup.add(m);
      };
      const wallH = Math.max(2.0, encH - wall);
      addPart(0, dropY + wall / 2, 0, outerW, wall, outerD);
      addPart(0, dropY + wall + wallH / 2, -outerD / 2 + wall / 2, outerW, wallH, wall);
      addPart(0, dropY + wall + wallH / 2, outerD / 2 - wall / 2, outerW, wallH, wall);
      addPart(-outerW / 2 + wall / 2, dropY + wall + wallH / 2, 0, wall, wallH, outerD - 2 * wall);
      addPart(outerW / 2 - wall / 2, dropY + wall + wallH / 2, 0, wall, wallH, outerD - 2 * wall);
    }
  }

  bindPointerEvents() {
    this.canvas.addEventListener("pointerdown", (e) => {
      this.canvas.setPointerCapture(e.pointerId);
      this.pointers.set(e.pointerId, { x: e.clientX, y: e.clientY, button: e.button, shift: e.shiftKey });
    });
    const endPtr = (e) => {
      this.pointers.delete(e.pointerId);
      if (this.pointers.size < 2) {
        this.prevPinchDist = null;
        this.prevMid = null;
      }
    };
    this.canvas.addEventListener("pointerup", endPtr);
    this.canvas.addEventListener("pointercancel", endPtr);
    this.canvas.addEventListener("pointermove", (e) => {
      const prev = this.pointers.get(e.pointerId);
      if (!prev) return;
      const dx = e.clientX - prev.x;
      const dy = e.clientY - prev.y;
      this.pointers.set(e.pointerId, { x: e.clientX, y: e.clientY, button: prev.button, shift: e.shiftKey });

      if (this.pointers.size === 1) {
        if (prev.button === 2 || prev.shift) {
          this.camState.panX -= dx * 0.14;
          this.camState.panY -= dy * 0.14;
        } else {
          this.camState.theta -= dx * 0.008;
          this.camState.phi -= dy * 0.008;
        }
        this.updateCamera();
      } else if (this.pointers.size === 2) {
        const pts = Array.from(this.pointers.values());
        const dist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
        const mid = { x: (pts[0].x + pts[1].x) / 2, y: (pts[0].y + pts[1].y) / 2 };
        if (this.prevPinchDist !== null && this.prevMid !== null) {
          this.camState.radius = Math.max(25, Math.min(300, this.camState.radius - (dist - this.prevPinchDist) * 0.35));
          this.camState.panX -= (mid.x - this.prevMid.x) * 0.14;
          this.camState.panY -= (mid.y - this.prevMid.y) * 0.14;
          this.updateCamera();
        }
        this.prevPinchDist = dist;
        this.prevMid = mid;
      }
    });
    this.canvas.addEventListener("contextmenu", (e) => e.preventDefault());
    this.canvas.addEventListener(
      "wheel",
      (e) => {
        e.preventDefault();
        this.camState.radius = Math.max(25, Math.min(300, this.camState.radius + e.deltaY * 0.08));
        this.updateCamera();
      },
      { passive: false }
    );
  }

  startLoop() {
    const tick = (now) => {
      if (!this.supported) return;
      requestAnimationFrame(tick);
      if (this.canvas.offsetParent !== null) {
        this.renderer.render(this.scene, this.camera);
        this.frameCount += 1;
        if (now - this.lastFpsTs >= 1000) {
          const fps = Math.round((this.frameCount * 1000) / (now - this.lastFpsTs));
          this.onFpsSample(fps);
          this.frameCount = 0;
          this.lastFpsTs = now;
        }
      }
    };
    requestAnimationFrame(tick);
  }
}
