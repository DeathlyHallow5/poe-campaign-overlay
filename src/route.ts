import routeJson from "./data/route.json";
import areasJson from "./data/areas.json";

export type SegmentType =
  | "text" | "area" | "waypoint" | "kill" | "arena" | "quest" | "quest_text"
  | "generic" | "logout" | "portal" | "trial" | "dir" | "copy" | "reward_quest";

export interface Segment { t: SegmentType; v: string; ru?: string; id?: string }
export interface Condition { flag: string; is: boolean }
export interface Step {
  i: number;
  act: number;
  segments: Segment[];
  tips: Segment[][];
  target?: string;
  when?: Condition[];
}
export interface Area { name: string; act: number; level: number; town: boolean }

export const ROUTE = routeJson as { sections: { title: string; act: number; start: number }[]; steps: Step[] };
export const AREAS = areasJson as Record<string, Area>;

export type Bandit = "KILL" | "ALIRA" | "KRAITYN" | "OAK";

export interface RouteOptions { leagueStart: boolean; bandit: Bandit; library: boolean }

export function flagsFor(o: RouteOptions): Set<string> {
  const f = new Set<string>();
  if (o.leagueStart) f.add("LEAGUE_START");
  if (o.library) f.add("LIBRARY");
  f.add("BANDIT_" + o.bandit);
  return f;
}

export function visibleSteps(steps: Step[], o: RouteOptions): Step[] {
  const flags = flagsFor(o);
  return steps.filter((s) => (s.when ?? []).every((c) => flags.has(c.flag) === c.is));
}

/** Index in `visible` of the first step whose original index >= savedI. */
export function positionOf(visible: Step[], savedI: number): number {
  const k = visible.findIndex((s) => s.i >= savedI);
  return k === -1 ? visible.length : k;
}

/**
 * Decide the new position after the player entered `areaId`.
 * Steps that *lead into* an area are completed when we arrive there.
 *
 * Towns are ambiguous (players go there to sell, logout, use portals), so a town
 * only completes the *next* travel step of the route. Normal zones are reliable:
 * we look for them forward up to the end of the next act, and if the zone is
 * behind us in the same act (we jumped too far, or the player went back), we
 * re-sync to just after the latest step leading into it.
 */
export function advanceOnArea(visible: Step[], pos: number, areaId: string): number {
  const area = AREAS[areaId];
  if (!area || visible.length === 0) return pos;
  pos = Math.max(0, Math.min(pos, visible.length));
  const cur = visible[Math.min(pos, visible.length - 1)];

  // already standing right after a step leading here (re-entry, zone reset)
  if (pos > 0 && visible[pos - 1].target === areaId) return pos;

  if (area.town) {
    const k = nextTarget(visible, pos);
    if (k !== -1 && visible[k].target === areaId) return k + 1;
    // town of a later act: we clearly progressed (e.g. after a long run without overlay)
    if (area.act > cur.act) {
      const j = visible.findIndex((s, idx) => idx >= pos && s.target === areaId);
      if (j !== -1) return j + 1;
    }
    return pos;
  }

  // forward: nearest match up to the end of the next act (any act if the zone is later)
  const lastAct = Math.max(cur.act + 1, area.act);
  for (let k = pos; k < visible.length && visible[k].act <= lastAct; k++) {
    if (visible[k].target === areaId) return k + 1;
  }

  // backward: only while we are still in the zone's own act
  if (area.act === cur.act) {
    for (let k = pos - 1; k >= 0 && visible[k].act === area.act; k--) {
      if (visible[k].target === areaId) return k + 1;
    }
  }
  return pos;
}

function nextTarget(visible: Step[], pos: number): number {
  for (let k = pos; k < visible.length; k++) if (visible[k].target) return k;
  return -1;
}

export function segmentText(s: Segment, lang: "ru" | "en"): string {
  return lang === "ru" && s.ru !== undefined ? s.ru : s.v;
}
