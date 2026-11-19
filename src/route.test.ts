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
  const idx = (target: string, from = 0) => vis.findIndex((s, k) => k >= from && s.target === target);

  it("town visit to sell does not skip zones of the route", () => {
    const coast = idx("1_1_2");
    // standing after "-> The Coast": next travel step is not the town
    expect(advanceOnArea(vis, coast + 1, "1_1_town")).toBe(coast + 1);
  });
  it("town completes the step when it is the next travel step", () => {
    const k = idx("1_1_town", 5);
    const prevTarget = vis.slice(0, k).map((s, j) => (s.target ? j : -1)).filter((j) => j >= 0).pop()!;
    expect(advanceOnArea(vis, prevTarget + 1, "1_1_town")).toBe(k + 1);
  });
  it("re-syncs backwards when the player is behind in the same act", () => {
    const mud = idx("1_1_3");
    const far = idx("1_1_8"); // Prisoner's Gate
    expect(advanceOnArea(vis, far + 1, "1_1_3")).toBe(mud + 1);
  });
  it("does not rewind into a previous act", () => {
    const act2 = vis.findIndex((s) => s.act === 2) + 3;
    expect(advanceOnArea(vis, act2, "1_1_3")).toBe(act2);
  });
  it("re-entering the same zone keeps position", () => {
    const mud = idx("1_1_3");
    expect(advanceOnArea(vis, mud + 1, "1_1_3")).toBe(mud + 1);
  });
  it("position survives option changes", () => {
    const savedI = vis[30].i;
    const other = visibleSteps(ROUTE.steps, { ...opts, leagueStart: false });
    expect(other[positionOf(other, savedI)].i).toBeGreaterThanOrEqual(savedI);
  });
});
