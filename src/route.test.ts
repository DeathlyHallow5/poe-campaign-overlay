import { describe, expect, it } from "vitest";
import { ROUTE, advanceOnArea, positionOf, visibleSteps } from "./route";

const opts = { leagueStart: true, bandit: "KILL" as const, library: false };

describe("route data", () => {
  it("has all 10 acts", () => {
    expect(new Set(ROUTE.steps.map((s) => s.act)).size).toBe(10);
  });
  it("filters bandit variants", () => {
    const kill = visibleSteps(ROUTE.steps, opts);
    const alira = visibleSteps(ROUTE.steps, { ...opts, bandit: "ALIRA" });
    expect(kill.length).not.toBe(alira.length);
  });
});

describe("auto advance", () => {
  const vis = visibleSteps(ROUTE.steps, opts);
  it("entering Lioneye's Watch after Hillock completes the travel step", () => {
    // step 0: kill Hillock, step 1: -> town
    expect(advanceOnArea(vis, 0, "1_1_town")).toBe(2);
  });
  it("entering The Coast moves past 'hand in' step", () => {
    expect(advanceOnArea(vis, 2, "1_1_2")).toBe(4);
  });
  it("unknown / backtracking area keeps position", () => {
    expect(advanceOnArea(vis, 4, "1_1_1")).toBe(4);
  });
  it("jumps forward when entering a later act zone", () => {
    const act3 = vis.find((s) => s.act === 3 && s.target && !s.target.includes("town"))!;
    const pos = advanceOnArea(vis, 0, act3.target!);
    expect(vis[pos - 1].target).toBe(act3.target);
    expect(vis[pos - 1].act).toBe(3);
  });
  it("position survives option changes", () => {
    const savedI = vis[30].i;
    const other = visibleSteps(ROUTE.steps, { ...opts, leagueStart: false });
    expect(other[positionOf(other, savedI)].i).toBeGreaterThanOrEqual(savedI);
  });
});
