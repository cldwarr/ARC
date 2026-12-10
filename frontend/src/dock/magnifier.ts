/**
 * Drives hover magnification and the water surface of ARC Dock (E15) on the
 * live DOM. The maths lives in `magnify.ts`; this file measures, springs and
 * writes CSS custom properties:
 *
 * - `--mag-x` on every row item: how far it moves aside (px);
 * - `--mag-s` on icons: their scale, from the bottom edge;
 * - `--mag-lift` on items: how far the icon rises, for a matching hit area.
 *
 * One animation loop runs only while something moves. The window region
 * grows (in steps) only while the Dock is hovered, so the raised surface and
 * the widened ends are never cut off (ADR-0008).
 */
import type { DockOverlay } from "@contracts/DockOverlay";
import type { RectDip } from "@contracts/RectDip";
import { type MagnifyItem, type Spring, magnify, settled, stepSpring, surfacePath } from "./magnify";

export interface RowItem {
  el: HTMLElement;
  /** The icon that grows (<img> or inline <svg>); null for items that only move aside. */
  icon: HTMLElement | SVGElement | null;
}

export interface MagnifierHost {
  dock: HTMLElement;
  surface: SVGPathElement;
  /** Row items in order, left to right. */
  row(): RowItem[];
  /** False while a menu is open, something is dragged or motion is reduced. */
  allowed(): boolean;
  /** Where the Dock rests in the viewport (no animation applied). */
  restingDock(): RectDip;
  dockRadius(): number;
  /** Icon scale under the pointer and bell width (CSS px). */
  params(): { maxScale: number; spread: number };
  /** Whether the Dock body rises like water under the icons. */
  water(): boolean;
  /** The envelope changed: the window region must follow. */
  envelopeChanged(): void;
}

/** Pointer spring: follows quickly, with a little lag, like a liquid. */
const FOLLOW = { omega: 26, zeta: 0.82 };
/** Strength spring: overshoots a bit on enter and leave, so the swell sloshes. */
const SWELL = { omega: 17, zeta: 0.5 };
/** The swell is this much wider than the icons' bell, so it holds them all. */
const SURFACE_SPREAD = 1.15;
/** Deepest trough below the resting edge (px); stays within the Dock padding. */
const MAX_DIP = 4;
/** The region grows in steps of this many pixels (fewer region updates). */
const ENVELOPE_STEP = 8;
/** Room the hover keeps above the raised surface (px). */
const HOVER_SLACK = 6;

/**
 * Where the swell peaks: the lift-weighted middle of the raised icons. Over
 * the icons this is the pointer; over a widget beside them the water stays
 * under the icons that grew. Coordinates as in `restingDock` (border box).
 */
function crestOf(items: readonly MagnifyItem[], lifts: readonly number[], pointer: number): number {
  let weight = 0;
  let sum = 0;
  items.forEach((item, i) => {
    const w = lifts[i] ?? 0;
    weight += w;
    sum += w * item.center;
  });
  return weight > 0.01 ? sum / weight : pointer;
}

function roundUp(v: number, step: number): number {
  return Math.ceil(Math.max(v, 0) / step) * step;
}

export class Magnifier {
  private readonly x: Spring = { value: 0, velocity: 0 };
  private readonly amp: Spring = { value: 0, velocity: 0 };
  private target: number | null = null;
  private frame = 0;
  private last = 0;
  private envGrow = 0;
  private envLift = 0;
  private rise = 0;
  /** The rise at full strength for the current pointer: where the swell is heading. */
  private peak = 0;
  private readonly shifted = new Set<HTMLElement>();

  constructor(private readonly host: MagnifierHost) {}

  /** The pointer moved inside the Dock window (viewport coordinates). */
  track(clientX: number, clientY: number): void {
    if (!this.host.allowed()) {
      this.reset();
      return;
    }
    const rest = this.host.restingDock();
    const inside =
      clientY >= rest.y - this.envLift - HOVER_SLACK &&
      clientY <= rest.y + rest.height &&
      clientX >= rest.x - this.envGrow &&
      clientX <= rest.x + rest.width + this.envGrow;
    if (!inside) {
      this.leave();
      return;
    }
    const local = clientX - rest.x;
    if (this.target === null && this.amp.value <= 0.001) {
      // Entering: the swell starts under the pointer instead of sweeping in.
      this.x.value = local;
      this.x.velocity = 0;
    }
    this.target = local;
    this.run();
  }

  /** The pointer left: everything settles back with a small slosh. */
  leave(): void {
    if (this.target === null) return;
    this.target = null;
    this.run();
  }

  /** Back to rest at once (a drag or a menu starts). */
  reset(): void {
    this.target = null;
    this.amp.value = 0;
    this.amp.velocity = 0;
    if (this.frame) cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.apply();
    this.finish();
  }

  /**
   * How far the surface rises, or is about to while hovered: tooltips and
   * previews are placed above it once and must not end up under the swell.
   */
  lift(): number {
    // `peak` is the icons' rise: tooltips clear the icons with or without water.
    return Math.max(0, this.rise, this.target === null ? 0 : this.peak);
  }

  /** The area the hovered Dock may cover, for the window region; null at rest. */
  envelope(): DockOverlay | null {
    if (this.envGrow === 0 && this.envLift === 0) return null;
    const rest = this.host.restingDock();
    return {
      rect: {
        x: rest.x - this.envGrow,
        y: rest.y - this.envLift,
        width: rest.width + 2 * this.envGrow,
        height: rest.height + this.envLift,
      },
      radius: this.host.dockRadius(),
    };
  }

  /** The Dock changed size: redraw the surface (at rest or mid-animation). */
  redraw(): void {
    if (!this.frame) this.apply();
  }

  private run(): void {
    if (this.frame) return;
    this.last = performance.now();
    this.frame = requestAnimationFrame((t) => this.tick(t));
  }

  private tick(now: number): void {
    this.frame = 0;
    const dt = (now - this.last) / 1000;
    this.last = now;
    const active = this.target !== null;
    if (active) stepSpring(this.x, this.target ?? 0, dt, FOLLOW.omega, FOLLOW.zeta);
    stepSpring(this.amp, active ? 1 : 0, dt, SWELL.omega, SWELL.zeta);
    this.apply();
    const resting = settled(this.amp, active ? 1 : 0, 0.002) && (!active || settled(this.x, this.target ?? 0, 0.2));
    if (!resting) {
      this.frame = requestAnimationFrame((t) => this.tick(t));
    } else if (!active) {
      this.amp.value = 0;
      this.amp.velocity = 0;
      this.apply();
      this.finish();
    }
  }

  /** Measures the row and writes one frame. */
  private apply(): void {
    const { dock, surface } = this.host;
    const rest = this.host.restingDock();
    const row = this.host.row();
    const items: MagnifyItem[] = row.map(({ el, icon }) => {
      const r = el.getBoundingClientRect();
      const shift = Number.parseFloat(el.style.getPropertyValue("--mag-x")) || 0;
      return {
        center: r.x + r.width / 2 - shift - rest.x,
        width: r.width,
        // clientWidth: layout size (no transform), also for an inline <svg>.
        icon: icon && r.width > 0 ? icon.clientWidth : 0,
      };
    });
    const params = this.host.params();
    const k = Math.min(Math.max(this.amp.value, 0), 1.5);
    const full = magnify(items, this.x.value, params, 1);
    const moving = k > 0.0005;
    dock.classList.toggle("is-magnifying", moving || this.target !== null);
    row.forEach(({ el, icon }, i) => {
      const shift = (full.shifts[i] ?? 0) * k;
      const scale = 1 + ((full.scales[i] ?? 1) - 1) * k;
      const lift = (full.lifts[i] ?? 0) * k;
      if (moving) {
        el.style.setProperty("--mag-x", `${shift.toFixed(2)}px`);
        el.style.setProperty("--mag-lift", `${lift.toFixed(2)}px`);
        icon?.style.setProperty("--mag-s", scale.toFixed(4));
        this.shifted.add(el);
      } else if (this.shifted.has(el)) {
        el.style.removeProperty("--mag-x");
        el.style.removeProperty("--mag-lift");
        icon?.style.removeProperty("--mag-s");
        this.shifted.delete(el);
      }
    });
    // The water: rises with the tallest icon; a negative strength dips it.
    this.rise = this.host.water() ? this.amp.value * full.lift : 0;
    this.peak = full.lift;
    const grow = full.grow * k;
    surface.setAttribute(
      "d",
      surfacePath({
        width: dock.offsetWidth,
        height: dock.offsetHeight,
        radius: this.host.dockRadius(),
        grow,
        crest: crestOf(items, full.lifts, this.x.value),
        rise: this.rise,
        spread: params.spread * SURFACE_SPREAD,
        maxDip: MAX_DIP,
        inset: 0.5,
      }),
    );
    const needGrow = roundUp(grow + 1, ENVELOPE_STEP);
    // Magnified icons rise above the Dock even when the water stays flat.
    const needLift = roundUp(Math.max(this.rise, full.lift * k) + HOVER_SLACK, ENVELOPE_STEP);
    if (moving && (needGrow > this.envGrow || needLift > this.envLift)) {
      this.envGrow = Math.max(this.envGrow, needGrow);
      this.envLift = Math.max(this.envLift, needLift);
      this.host.envelopeChanged();
    }
  }

  /** At rest: the region shrinks back to the Dock body. */
  private finish(): void {
    this.rise = 0;
    this.peak = 0;
    this.host.dock.classList.remove("is-magnifying");
    if (this.envGrow === 0 && this.envLift === 0) return;
    this.envGrow = 0;
    this.envLift = 0;
    this.host.envelopeChanged();
  }
}
