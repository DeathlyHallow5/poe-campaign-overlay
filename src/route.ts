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
 */
export function advanceOnArea(visible: Step[], pos: number, areaId: string, lookahead = 15): number {
  for (let k = pos; k < Math.min(visible.length, pos + lookahead); k++) {
    if (visible[k].target === areaId) return k + 1;
  }
  // Big jump forward only into a later act and never on towns (logout spam).
  const area = AREAS[areaId];
  const cur = visible[Math.min(pos, visible.length - 1)];
  if (area && cur && !area.town && area.act > cur.act) {
    const k = visible.findIndex((s, idx) => idx >= pos && s.target === areaId);
    if (k !== -1) return k + 1;
  }
  return pos;
}

export function segmentText(s: Segment, lang: "ru" | "en"): string {
  return lang === "ru" && s.ru !== undefined ? s.ru : s.v;
}
