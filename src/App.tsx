import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import {
  AREAS, ROUTE, Bandit, Segment, Step,
  advanceOnArea, positionOf, segmentText, visibleSteps,
} from "./route";

interface Hotkeys { toggle: string; edit: string; next: string; prev: string }

const DEFAULT_KEYS: Hotkeys = {
  toggle: "Ctrl+Shift+F1",
  edit: "Ctrl+Shift+F2",
  next: "Ctrl+Shift+PageDown",
  prev: "Ctrl+Shift+PageUp",
};

const KEY_LABELS: Record<keyof Hotkeys, string> = {
  toggle: "Показать / скрыть",
  edit: "Настройки",
  next: "Следующий шаг",
  prev: "Предыдущий шаг",
};

/** Turn a keydown into "Ctrl+Shift+F1" style text understood by the backend. */
function comboFromEvent(e: React.KeyboardEvent): string | null {
  const code = e.code;
  if (/^(Control|Shift|Alt|Meta)(Left|Right)$/.test(code)) return null;
  let key = code;
  if (code.startsWith("Key")) key = code.slice(3);
  else if (code.startsWith("Digit")) key = code.slice(5);
  else if (code.startsWith("Numpad")) key = "Num" + code.slice(6);
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.shiftKey) parts.push("Shift");
  if (e.altKey) parts.push("Alt");
  if (parts.length === 0 && !/^F\d+$/.test(key)) return null; // plain letters would break typing in game
  parts.push(key);
  return parts.join("+");
}

interface Settings {
  leagueStart: boolean;
  bandit: Bandit;
  library: boolean;
  lang: "ru" | "en";
  opacity: number;
  scale: number;
  showNext: number;
  logPath: string;
  keys: Hotkeys;
}

const DEFAULTS: Settings = {
  leagueStart: true,
  bandit: "KILL",
  library: false,
  lang: "ru",
  opacity: 0.82,
  scale: 1,
  showNext: 2,
  logPath: "",
  keys: DEFAULT_KEYS,
};

function load<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? { ...fallback, ...JSON.parse(raw) } : fallback;
  } catch {
    return fallback;
  }
}

const BRIDGE_TEXT: Record<string, string> = {
  ok: "✅ плагин CampaignOverlayBridge передаёт данные",
  stale: "⚠️ нет свежих данных — ExileApi закрыт или плагин выключен (работает Client.txt)",
  missing: "⚠️ файл плагина не найден — установи CampaignOverlayBridge (работает Client.txt)",
};

const IS_TAURI = "__TAURI_INTERNALS__" in window;
const NORMAL_SIZE = new LogicalSize(460, 300);
const EDIT_SIZE = new LogicalSize(460, 800);

function Seg({ s, lang }: { s: Segment; lang: "ru" | "en" }) {
  return <span className={`seg seg-${s.t}`}>{segmentText(s, lang)}</span>;
}

function StepLine({ step, lang, current }: { step: Step; lang: "ru" | "en"; current?: boolean }) {
  return (
    <div className={current ? "step current" : "step next"}>
      <div className="step-text">
        {step.segments.map((s, k) => <Seg key={k} s={s} lang={lang} />)}
      </div>
      {current && step.tips.length > 0 && (
        <ul className="tips">
          {step.tips.map((tip, k) => (
            <li key={k}>{tip.map((s, j) => <Seg key={j} s={s} lang={lang} />)}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

export default function App() {
  const [settings, setSettings] = useState<Settings>(() => load("pco.settings", DEFAULTS));
  const [savedI, setSavedI] = useState<number>(() => load("pco.progress", { i: 0 }).i);
  const [zone, setZone] = useState<{ id: string; level: number } | null>(null);
  const [char, setChar] = useState<{ name: string; cls: string; level: number } | null>(null);
  const [edit, setEdit] = useState<boolean>(false);
  const [status, setStatus] = useState<string>("Лог не подключён");
  const [logTime, setLogTime] = useState<string>("");
  const [variant, setVariant] = useState<"log" | "exileapi">("log");
  const [bridge, setBridge] = useState<string>("");
  const [candidates, setCandidates] = useState<string[]>([]);
  const [keyErrors, setKeyErrors] = useState<string[]>([]);
  const [draftKeys, setDraftKeys] = useState<Hotkeys>(() => load("pco.settings", DEFAULTS).keys ?? DEFAULT_KEYS);

  const applyKeys = useCallback(async (keys: Hotkeys) => {
    if (!IS_TAURI) return;
    const errs = await invoke<string[]>("set_hotkeys", { keys });
    setKeyErrors(errs);
  }, []);

  const visible = useMemo(() => visibleSteps(ROUTE.steps, settings), [settings.leagueStart, settings.bandit, settings.library]);
  const pos = Math.min(positionOf(visible, savedI), visible.length);

  // keep refs for event handlers
  const visRef = useRef(visible);
  const posRef = useRef(pos);
  visRef.current = visible;
  posRef.current = pos;

  const setPos = useCallback((p: number) => {
    const vis = visRef.current;
    const clamped = Math.max(0, Math.min(p, vis.length));
    const i = clamped >= vis.length ? Number.MAX_SAFE_INTEGER : vis[clamped].i;
    setSavedI(i);
    localStorage.setItem("pco.progress", JSON.stringify({ i }));
  }, []);

  const update = (patch: Partial<Settings>) => {
    setSettings((s) => {
      const n = { ...s, ...patch };
      localStorage.setItem("pco.settings", JSON.stringify(n));
      return n;
    });
  };

  // ---- connect to Client.txt ----
  const connect = useCallback(async (path: string) => {
    if (!IS_TAURI || !path) return false;
    try {
      const real = await invoke<string>("start_watcher", { path });
      setStatus("✅ Лог подключён");
      update({ logPath: real });
      return true;
    } catch (e) {
      setStatus("❌ " + String(e));
      return false;
    }
  }, []);

  const detect = useCallback(async () => {
    if (!IS_TAURI) return [];
    const found = await invoke<string[]>("detect_log_paths");
    setCandidates(found);
    if (found.length === 0) setStatus("Client.txt не найден автоматически — укажи путь вручную");
    return found;
  }, []);

  useEffect(() => {
    applyKeys({ ...DEFAULT_KEYS, ...settings.keys });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // ---- events from backend, then connect the log ----
  // Listeners must be registered BEFORE start_watcher: it immediately emits the
  // current zone/level from the log history, and events sent earlier are lost.
  const startedRef = useRef(false);
  useEffect(() => {
    if (!IS_TAURI) {
      setEdit(true);
      return;
    }
    let cancelled = false;
    const un: Array<Promise<() => void>> = [];
    un.push(listen<{ areaId: string; areaLevel: number; replay: boolean }>("poe-area", (e) => {
      setZone({ id: e.payload.areaId, level: e.payload.areaLevel });
      const np = advanceOnArea(visRef.current, posRef.current, e.payload.areaId);
      if (np !== posRef.current) setPos(np);
    }));
    un.push(listen<string>("poe-log-time", (e) => setLogTime(e.payload)));
    un.push(listen("poe-watch-ok", () => setStatus("✅ Лог подключён")));
    un.push(listen<string>("poe-bridge-status", (e) => setBridge(e.payload)));
    un.push(listen<{ name: string; class: string; level: number }>("poe-level", (e) => {
      setChar({ name: e.payload.name, cls: e.payload.class, level: e.payload.level });
    }));
    un.push(listen<string>("hotkey", (e) => {
      if (e.payload === "next") setPos(posRef.current + 1);
      if (e.payload === "prev") setPos(posRef.current - 1);
      if (e.payload === "edit") setEdit((v) => !v);
    }));
    un.push(listen<string>("poe-watch-error", (e) => setStatus("⚠️ Ошибка чтения лога: " + e.payload)));
    Promise.all(un).then(async () => {
      if (cancelled || startedRef.current) return;
      startedRef.current = true;
      const v = await invoke<"log" | "exileapi">("build_variant").catch(() => "log" as const);
      setVariant(v);
      if (v === "exileapi") await invoke("start_bridge").catch((e) => setBridge("error: " + String(e)));
      const saved = load("pco.settings", DEFAULTS).logPath;
      if (saved && (await connect(saved))) return;
      const found = await detect();
      if (found.length > 0) await connect(found[0]);
      else setEdit(true);
    });
    return () => {
      cancelled = true;
      un.forEach((p) => p.then((f) => f()));
    };
  }, [setPos, connect, detect]);

  // ---- edit mode: clickable + bigger; normal: click-through ----
  useEffect(() => {
    if (!IS_TAURI) return;
    invoke("set_click_through", { enabled: !edit }).catch(() => {});
    getCurrentWindow().setSize(edit ? EDIT_SIZE : NORMAL_SIZE).catch(() => {});
  }, [edit]);

  const lang = settings.lang;
  const step = visible[pos];
  const next = visible.slice(pos + 1, pos + 1 + settings.showNext);
  const act = step?.act ?? 10;
  const actSteps = visible.filter((s) => s.act === act);
  const actIndex = step ? actSteps.indexOf(step) + 1 : actSteps.length;
  const area = zone ? AREAS[zone.id] : undefined;
  const diff = char && zone ? char.level - zone.level : null;
  const diffClass = diff === null ? "" : diff < -2 ? "bad" : diff > 4 ? "high" : "good";

  return (
    <div
      className={edit ? "overlay edit" : "overlay"}
      style={{ "--bg": settings.opacity, fontSize: `${14 * settings.scale}px` } as CSSProperties}
    >
      <div className="header" data-tauri-drag-region>
        <span className="act" data-tauri-drag-region>Акт {act}</span>
        <span className="zone" data-tauri-drag-region>
          {area ? area.name : zone ? zone.id : "—"}
          {zone && <span className="lvl"> · зона {zone.level}</span>}
        </span>
        {char && <span className={`char ${diffClass}`}>ур. {char.level}</span>}
        {variant === "exileapi" && (
          <span className={bridge === "ok" ? "bridge on" : "bridge off"} data-tauri-drag-region
            title={BRIDGE_TEXT[bridge] ?? ""}>⚡</span>
        )}
        <span className="progress" data-tauri-drag-region>{actIndex}/{actSteps.length}</span>
      </div>

      {step ? (
        <>
          <StepLine step={step} lang={lang} current />
          {next.map((s) => <StepLine key={s.i} step={s} lang={lang} />)}
        </>
      ) : (
        <div className="step current">🎉 Кампания пройдена! Добро пожаловать в карты.</div>
      )}

      {!edit && (
        <div className="hint">
          {settings.keys.next}/{settings.keys.prev.split("+").pop()} — шаг · {settings.keys.edit} — настройки · {settings.keys.toggle} — скрыть
        </div>
      )}

      {edit && (
        <div className="settings">
          <div className="row title">⚙️ Настройки (перетаскивай окно за верхнюю строку)</div>

          <label>Путь к Client.txt</label>
          <div className="row">
            <input value={settings.logPath} onChange={(e) => update({ logPath: e.target.value })}
              placeholder="D:\SteamLibrary\steamapps\common\Path of Exile\logs\Client.txt" />
          </div>
          <div className="row">
            <button onClick={() => connect(settings.logPath)}>Подключить</button>
            <button onClick={detect}>Найти автоматически</button>
          </div>
          {candidates.map((c) => (
            <div className="row" key={c}><button className="link" onClick={() => connect(c)}>{c}</button></div>
          ))}
          <div className="status">{status}</div>
          {variant === "exileapi" && (
            <div className={bridge === "ok" ? "status" : "status error"}>
              ExileApi: {BRIDGE_TEXT[bridge] ?? (bridge || "ожидание…")}
            </div>
          )}
          {logTime && (
            <div className="status">
              Последняя запись в логе: {logTime}{zone ? ` · зона ${AREAS[zone.id]?.name ?? zone.id}` : ""}
            </div>
          )}

          <div className="row">
            <label><input type="checkbox" checked={settings.leagueStart}
              onChange={(e) => update({ leagueStart: e.target.checked })} /> Старт лиги (больше подсказок)</label>
          </div>
          <div className="row">
            <label><input type="checkbox" checked={settings.library}
              onChange={(e) => update({ library: e.target.checked })} /> Библиотека (Сиоса, акт 3)</label>
          </div>
          <div className="row">
            <label>Бандиты:&nbsp;
              <select value={settings.bandit} onChange={(e) => update({ bandit: e.target.value as Bandit })}>
                <option value="KILL">Убить всех (+1 пассивка)</option>
                <option value="ALIRA">Помочь Алире</option>
                <option value="KRAITYN">Помочь Крайтину</option>
                <option value="OAK">Помочь Оуку</option>
              </select>
            </label>
          </div>
          <div className="row">
            <label>Язык подсказок:&nbsp;
              <select value={lang} onChange={(e) => update({ lang: e.target.value as "ru" | "en" })}>
                <option value="ru">Русский</option>
                <option value="en">English</option>
              </select>
            </label>
          </div>
          <div className="row">
            <label>Прозрачность фона&nbsp;
              <input type="range" min={0.2} max={1} step={0.05} value={settings.opacity}
                onChange={(e) => update({ opacity: Number(e.target.value) })} /></label>
          </div>
          <div className="row">
            <label>Размер текста&nbsp;
              <input type="range" min={0.8} max={1.6} step={0.05} value={settings.scale}
                onChange={(e) => update({ scale: Number(e.target.value) })} /></label>
          </div>
          <div className="row">
            <label>Следующих шагов&nbsp;
              <input type="number" min={0} max={5} value={settings.showNext}
                onChange={(e) => update({ showNext: Number(e.target.value) })} /></label>
          </div>

          <div className="row">
            <button onClick={() => setPos(pos - 1)}>◀ Шаг</button>
            <button onClick={() => setPos(pos + 1)}>Шаг ▶</button>
            <select value={act} onChange={(e) => {
              const a = Number(e.target.value);
              setPos(visible.findIndex((s) => s.act === a));
            }}>
              {ROUTE.sections.map((s) => <option key={s.act} value={s.act}>{s.title}</option>)}
            </select>
            <button onClick={() => { if (confirm("Начать маршрут заново?")) setPos(0); }}>Сброс</button>
          </div>

          <div className="row title">⌨️ Горячие клавиши (кликни в поле и нажми сочетание)</div>
          {(Object.keys(KEY_LABELS) as (keyof Hotkeys)[]).map((k) => (
            <div className="row" key={k}>
              <span className="key-label">{KEY_LABELS[k]}</span>
              <input className="key-input" readOnly value={draftKeys[k]}
                onKeyDown={(e) => {
                  e.preventDefault();
                  const c = comboFromEvent(e);
                  if (c) setDraftKeys((d) => ({ ...d, [k]: c }));
                }} />
            </div>
          ))}
          <div className="row">
            <button onClick={async () => { update({ keys: draftKeys }); await applyKeys(draftKeys); }}>Применить клавиши</button>
            <button onClick={async () => { setDraftKeys(DEFAULT_KEYS); update({ keys: DEFAULT_KEYS }); await applyKeys(DEFAULT_KEYS); }}>По умолчанию</button>
          </div>
          {keyErrors.map((e) => <div className="status error" key={e}>⚠️ {e}</div>)}

          <div className="row">
            <button className="primary" onClick={() => setEdit(false)}>Готово ({settings.keys.edit})</button>
            <button onClick={() => invoke("quit_app")}>Выход</button>
          </div>
          <div className="credits">
            Маршрут: exile-leveling © HeartofPhos (MIT). Только чтение Client.txt — память игры не читается.
          </div>
        </div>
      )}
    </div>
  );
}
