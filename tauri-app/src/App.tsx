import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { LazyMotion, domAnimation, useReducedMotion } from "motion/react";
import { ScanSearch, Settings, SquarePen } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Answer } from "@/components/popup/Answer";
import { HintGroup } from "@/components/popup/Hint";
import { IconButton } from "@/components/popup/IconButton";
import { Island, type Shape, type Visibility } from "@/components/popup/Island";
import { AsideOrb } from "@/components/mascot";
import { ACTION_LABEL, AnswerActions, ContextCard, ContextPreview, StepBar, type Action, type Context } from "@/components/popup/Context";
import { ScrollArea, scrollToEnd } from "@/components/popup/ScrollArea";
import { StatusLine } from "@/components/popup/StatusLine";
import * as motion from "@/lib/motion";
import { ORB_MOOD, isMood, type Expression, type Mood } from "@/lib/face";

type Message = { role: "user" | "assistant" | "error"; text: string; status?: string; context?: Context };
type Turn = { question: string; context?: Context; answer?: Message };

const BAR = 56;
const PANEL_MAX = 480;
const SLEEP_AFTER_MS = 25_000;
const SURPRISE_SUMMONS = 3;
const SURPRISE_WINDOW_MS = 20_000;
const SURPRISE_MS = 1400;
const WINCE_MS = 1100;


function toTurns(messages: Message[]): Turn[] {
  const turns: Turn[] = [];
  for (const message of messages) {
    if (message.role === "user") turns.push({ question: message.text, context: message.context });
    else if (turns.length) turns[turns.length - 1].answer = message;
  }
  return turns;
}

/** An answer ready to paste back: a reply wrapped in a single code block is unwrapped. */
function plainAnswer(text: string) {
  const fenced = text.trim().match(/^```[\w-]*\n([\s\S]*?)\n```$/);
  return fenced ? fenced[1] : text.trim();
}

/** A captured region that arrives this soon before a summon belongs to that summon. */
const CAPTURE_FRESH_MS = 4000;
/** Dragging the orb further than this starts a capture instead of a click. */
const DRAG_PX = 8;

function useDarkLook() {
  const read = () => document.documentElement.dataset.theme === "dark";
  const [dark, setDark] = useState(read);
  useEffect(() => {
    const observer = new MutationObserver(() => setDark(read()));
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => observer.disconnect();
  }, []);
  return dark;
}

/** Where the orb is docked: its centre, as a share of the screen height. */
/** Where the orb sits on the edge by default: its centre, as a share of the screen height. */
const ORB_Y_DEFAULT = 0.3;
const ORB_SIZE = 64;

/**
 * Reports the clickable parts of the strip (elements marked `data-hit`: the orb, and the panel
 * while it's shown) to Rust, which keeps everything else click-through. Measured 20 times a second,
 * so animations are followed closely enough without a per-frame loop.
 */
function useHitRects() {
  useEffect(() => {
    let sent = "";
    const id = window.setInterval(() => {
      const rects = [...document.querySelectorAll("[data-hit]")]
        .map((el) => el.getBoundingClientRect())
        .filter((r) => r.width > 2 && r.height > 2)
        .map((r) => ({ x: Math.floor(r.left) - 2, y: Math.floor(r.top) - 2, width: Math.ceil(r.width) + 4, height: Math.ceil(r.height) + 4 }));
      const key = JSON.stringify(rects);
      if (key === sent) return;
      sent = key;
      invoke("set_hit_rects", { rects });
    }, 50);
    return () => window.clearInterval(id);
  }, []);
}

function App() {
  const reduce = useReducedMotion() ?? false;
  const dark = useDarkLook();
  const inputRef = useRef<HTMLInputElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);
  const capped = useRef(false);

  const [messages, setMessages] = useState<Message[]>([]);
  const [input, setInput] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [contentHeight, setContentHeight] = useState(0);
  const [moving, setMoving] = useState(false);
  const [mood, setMood] = useState<Mood | null>(null);
  const [sleepy, setSleepy] = useState(false);
  const [surprised, setSurprised] = useState(false);
  const [wincing, setWincing] = useState(false);
  const summons = useRef<number[]>([]);
  // What the user handed Aside for their next question, and when a capture last arrived.
  const [context, setContext] = useState<Context | null>(null);
  const contextRef = useRef(context);
  contextRef.current = context;
  const captureAt = useRef(0);
  // A drag on the orb: mostly vertical moves it along the edge; anything else starts a capture.
  const orbDrag = useRef<{ x: number; y: number; from: number; mode: "move" | "capture" | null } | null>(null);
  const [orbY, setOrbY] = useState(ORB_Y_DEFAULT);
  useEffect(() => {
    invoke<number>("get_orb_y").then(setOrbY, () => {});
  }, []);
  useEffect(() => {
    document.documentElement.style.setProperty("--home-orb-y", `${orbY * 100}vh`);
  }, [orbY]);
  // "Show me": the steps lit up on screen from the latest answer about a capture.
  const [steps, setSteps] = useState<{ index: number; count: number } | null>(null);
  // Width of the bar's button hint while it shows; the input fades out underneath it.
  const [hintWidth, setHintWidth] = useState<number | null>(null);

  const [vis, setVis] = useState<Visibility>("hidden");
  const visRef = useRef(vis);
  visRef.current = vis;
  const reduceRef = useRef(reduce);
  reduceRef.current = reduce;
  const timer = useRef<number | undefined>(undefined);

  const turns = toTurns(messages);
  const last = messages[messages.length - 1];
  const panelOpen = messages.some((m) => m.role === "error" || (m.role === "assistant" && m.text));
  const thinking = streaming && !(last?.role === "assistant" && last.text);
  const status = streaming && last?.role === "assistant" && !last.text ? last.status : undefined;
  const shape: Shape = panelOpen || context ? "panel" : "pill";
  const done = !streaming && last?.role === "assistant" && !!last.text;
  const failed = !streaming && last?.role === "error";
  const placeholder = context
    ? context.kind === "text"
      ? "Ask about the selection"
      : "Ask about the capture"
    : panelOpen
      ? "Ask a follow-up"
      : "Ask anything";
  const errorCount = messages.filter((m) => m.role === "error").length;
  const panelHeight = Math.min(BAR + contentHeight, PANEL_MAX);

  // Most urgent first: what it is doing now, then how it feels about the last thing that happened.
  const expression: Expression =
    surprised
      ? "surprised"
      : vis === "arriving"
        ? "waking"
        : thinking
          ? status
            ? "searching"
            : "thinking"
          : streaming
            ? (mood ?? "neutral")
            : sleepy
              ? "sleepy"
              : input.length > 0
                ? "attentive"
                : failed
                  ? wincing
                    ? "wince"
                    : "concerned"
                  : done
                    ? mood && mood !== "neutral"
                      ? mood
                      : "pleased"
                    : "neutral";

  useHitRects();

  function arrive() {
    window.clearTimeout(timer.current);
    const now = Date.now();
    summons.current = [...summons.current.filter((t) => now - t < SURPRISE_WINDOW_MS), now];
    if (summons.current.length >= SURPRISE_SUMMONS) {
      summons.current = [];
      setSurprised(true);
      window.setTimeout(() => setSurprised(false), SURPRISE_MS);
    }
    setVis("arriving");
    inputRef.current?.focus();
    timer.current = window.setTimeout(
      () => {
        if (visRef.current === "arriving") setVis("open");
      },
      reduceRef.current ? motion.reducedMs : motion.arriveMs,
    );
  }

  function close() {
    if (visRef.current !== "open" && visRef.current !== "arriving") return;
    window.clearTimeout(timer.current);
    setVis("closing");
    timer.current = window.setTimeout(
      async () => {
        if (visRef.current !== "closing") return;
        await invoke("dismiss");
        if (visRef.current === "closing") setVis("hidden");
      },
      reduceRef.current ? motion.reducedMs : motion.closeMs,
    );
  }

  function reopen() {
    window.clearTimeout(timer.current);
    setVis("open");
    getCurrentWindow()
      .setFocus()
      .catch(() => {})
      .finally(() => inputRef.current?.focus());
  }

  useEffect(() => {
    const unlisteners = [
      listen<{ selection?: string | null } | null>("popup-shown", (e) => {
        const selection = e.payload?.selection;
        if (selection) setContext({ kind: "text", text: selection });
        else if (Date.now() - captureAt.current > CAPTURE_FRESH_MS) setContext(null);
        arrive();
      }),
      listen<{ count: number }>("ai-points", (e) =>
        setSteps((prev) => (e.payload.count ? { index: prev?.index ?? 0, count: e.payload.count } : null)),
      ),
      listen<{ index: number; count: number }>("points-active", (e) => setSteps(e.payload)),
      listen<{ thumb: string }>("capture-ready", (e) => {
        captureAt.current = Date.now();
        setContext({ kind: "image", thumb: e.payload.thumb });
      }),
      listen("popup-hide-request", () => (visRef.current === "closing" ? reopen() : close())),
      listen<{ text: string }>("ai-chunk", (e) => {
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          if (last?.role !== "assistant") return [...prev, { role: "assistant", text: e.payload.text }];
          return [...prev.slice(0, -1), { ...last, text: last.text + e.payload.text, status: undefined }];
        });
      }),
      listen("ai-clear", () =>
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          if (last?.role !== "assistant") return prev;
          return [...prev.slice(0, -1), { ...last, text: "" }];
        }),
      ),
      listen<{ text: string }>("ai-status", (e) =>
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          if (last?.role !== "assistant") return [...prev, { role: "assistant", text: "", status: e.payload.text }];
          return [...prev.slice(0, -1), { ...last, status: e.payload.text }];
        }),
      ),
      listen<{ mood: string }>("ai-mood", (e) => {
        if (isMood(e.payload.mood)) setMood(e.payload.mood);
      }),
      listen("ai-done", () => setStreaming(false)),
      listen<{ message: string }>("ai-error", (e) => {
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          const kept = last?.role === "assistant" && !last.text ? prev.slice(0, -1) : prev;
          return [...kept, { role: "error", text: e.payload.message }];
        });
        setStreaming(false);
      }),
    ];

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      unlisteners.forEach((p) => p.then((f) => f()));
      window.removeEventListener("keydown", onKeyDown);
      window.clearTimeout(timer.current);
    };
  }, []);

  useEffect(() => {
    if (!streaming) inputRef.current?.focus();
  }, [streaming]);

  useEffect(() => {
    if (panelOpen) setInput("");
  }, [panelOpen]);

  // An error makes it wince once, then it stays concerned until something else happens.
  useEffect(() => {
    if (!errorCount) return;
    setWincing(true);
    const t = window.setTimeout(() => setWincing(false), WINCE_MS);
    return () => window.clearTimeout(t);
  }, [errorCount]);

  // Left open with nothing happening, it dozes off; anything the user does wakes it.
  useEffect(() => {
    setSleepy(false);
    if (vis !== "open" || streaming) return;
    const t = window.setTimeout(() => setSleepy(true), SLEEP_AFTER_MS);
    return () => window.clearTimeout(t);
  }, [vis, streaming, input, messages.length]);

  function followBottom() {
    const scroll = scrollRef.current;
    if (scroll && capped.current && stickToBottom.current) scrollToEnd(scroll);
  }
  useLayoutEffect(() => {
    const content = contentRef.current;
    const scroll = scrollRef.current;
    if (!content || !scroll) return;
    const measure = () => {
      setContentHeight(content.offsetHeight);
      capped.current = BAR + content.offsetHeight > PANEL_MAX;
      followBottom();
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(content);
    observer.observe(scroll);
    return () => observer.disconnect();
  }, []);

  /** Asks the typed question, or runs an action on the context (Enter with nothing typed explains it). */
  function send(action?: Action) {
    const text = input.trim();
    if (streaming || (!text && !context)) return;
    const act: Action | undefined = action ?? (!text && context ? "explain" : undefined);
    const what = context?.kind === "image" ? "the capture" : "the selection";
    const label = act ? `${ACTION_LABEL[act]} ${what}` : text;
    stickToBottom.current = true;
    setMessages((prev) => [...prev, { role: "user", text: label, context: context ?? undefined }]);
    setMood(null);
    if (panelOpen || context) setInput("");
    setStreaming(true);
    invoke("ask", {
      text: act ? "" : text,
      selection: context?.kind === "text" ? context.text : null,
      action: act ?? null,
      withImage: context?.kind === "image",
    });
    setContext(null);
  }

  const lastTurn = turns[turns.length - 1];
  const lastAnswer = done && lastTurn?.answer?.role === "assistant" ? lastTurn.answer.text : null;
  const canReplace = !!lastAnswer && lastTurn?.context?.kind === "text";

  function step(delta: number) {
    emitTo("pointer", "points-step", { delta }).catch(() => {});
  }

  function copyAnswer() {
    if (lastAnswer) navigator.clipboard.writeText(plainAnswer(lastAnswer)).catch(() => {});
  }

  /** Pastes the answer over the selection in the user's app, and closes. */
  function replaceSelection() {
    if (!canReplace || !lastAnswer) return;
    invoke("replace_selection", { text: plainAnswer(lastAnswer) });
    close();
  }

  function newChat() {
    invoke("new_chat");
    setMessages([]);
    setContext(null);
    setMood(null);
    inputRef.current?.focus();
  }

  function onUserScroll(el: HTMLDivElement) {
    stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 1;
  }

  const bar = (
    <div className="flex h-full items-center gap-2 pr-3 pl-5">
      <input
        ref={inputRef}
        value={input}
        onChange={(e) => {
          setInput(e.currentTarget.value);
        }}
        onKeyDown={(e) => {
          const key = e.key.toLowerCase();
          if (e.key === "Enter" && e.ctrlKey) {
            e.preventDefault();
            replaceSelection();
          } else if (e.key === "Enter") {
            send();
          } else if (e.ctrlKey && !e.shiftKey && (key === "t" || key === "r") && contextRef.current?.kind === "text") {
            e.preventDefault();
            send(key === "t" ? "translate" : "rewrite");
          } else if (e.ctrlKey && (e.key === "ArrowDown" || e.key === "ArrowUp") && steps && steps.index >= 0) {
            e.preventDefault();
            step(e.key === "ArrowDown" ? 1 : -1);
          } else if (e.ctrlKey && e.shiftKey && key === "c" && lastAnswer) {
            e.preventDefault();
            copyAnswer();
          }
        }}
        disabled={streaming}
        placeholder={placeholder}
        aria-label={placeholder}
        autoFocus
        style={
          hintWidth === null
            ? undefined
            : { maskImage: `linear-gradient(to left, transparent ${hintWidth + 4}px, #000 ${hintWidth + 28}px)` }
        }
        className="h-full min-w-0 flex-1 bg-transparent text-input text-title caret-caret outline-none placeholder:text-muted disabled:text-muted"
      />
      <HintGroup active={vis === "open"} onWidth={setHintWidth}>
        <IconButton label="Capture part of the screen" onClick={() => invoke("start_capture")}>
          <ScanSearch aria-hidden />
        </IconButton>
        <IconButton label="Settings" onClick={() => invoke("open_settings_window")}>
          <Settings aria-hidden />
        </IconButton>
        <IconButton label="New chat" onClick={newChat} disabled={streaming}>
          <SquarePen aria-hidden />
        </IconButton>
      </HintGroup>
    </div>
  );

  const content = (
    <ScrollArea viewportRef={scrollRef} locked={moving} onUserScroll={onUserScroll}>
      <div ref={contentRef} aria-live="polite" className="island-content">
        <div className="island-sheet">
          {turns.map((turn, i) => (
            <section key={i} className="mt-6 first:mt-0">
              {turn.context && (
                <div className="mb-2">
                  <ContextPreview context={turn.context} lines={2} />
                </div>
              )}
              <p className="line-clamp-2 text-meta text-muted">{turn.question}</p>
              <div className="mt-2">
                <TurnAnswer answer={turn.answer} complete={!streaming || i < turns.length - 1} />
              </div>
            </section>
          ))}
          {lastAnswer && steps && <StepBar index={steps.index} count={steps.count} onStep={step} />}
          {lastAnswer && <AnswerActions onCopy={copyAnswer} onReplace={canReplace ? replaceSelection : undefined} />}
          {context && (
            <ContextCard
              context={context}
              onAction={(action) => send(action)}
              onRemove={() => {
                setContext(null);
                inputRef.current?.focus();
              }}
            />
          )}
        </div>
      </div>
    </ScrollArea>
  );

  return (
    <LazyMotion features={domAnimation} strict>
      <>
        <Island
          vis={vis}
          shape={shape}
          panelHeight={panelHeight}
          panelRadius={dark ? 24 : 20}
          errorKey={errorCount}
          streaming={streaming}
          reduce={reduce}
          onMoving={setMoving}
          bar={bar}
          barInteractive={vis === "open"}
          content={content}
          caption={
            status ? (
              <p role="status" className="orb-caption">
                {status}
              </p>
            ) : null
          }
        />
        {/* Aside's home: docked half past the screen edge, out beside the panel when summoned. */}
        <AsideOrb
          placement="edge"
          top={`${orbY * 100}%`}
          size={ORB_SIZE}
          mood={vis === "hidden" ? "idle" : ORB_MOOD[expression]}
          docked={vis === "hidden" || vis === "closing"}
          look={dark ? "ink" : "paper"}
          boxProps={{
            "data-hit": true,
            role: "button",
            "aria-label": vis === "hidden" ? "Open Aside" : "Close Aside",
            // Click summons or closes. Drag up or down to move the orb along the edge (remembered);
            // drag away from the edge to capture part of the screen (drag-to-ask).
            onPointerDown: (e) => {
              orbDrag.current = { x: e.clientX, y: e.clientY, from: orbY, mode: null };
              e.currentTarget.setPointerCapture(e.pointerId);
              // Keep the strip taking the mouse while dragging, even off the orb's last known spot.
              invoke("set_hit_hold", { hold: true });
            },
            onPointerMove: (e) => {
              const drag = orbDrag.current;
              if (!drag || drag.mode === "capture") return;
              const dx = e.clientX - drag.x;
              const dy = e.clientY - drag.y;
              if (!drag.mode) {
                if (Math.hypot(dx, dy) <= DRAG_PX) return;
                drag.mode = Math.abs(dy) > Math.abs(dx) * 1.2 ? "move" : "capture";
                if (drag.mode === "capture") {
                  invoke("set_hit_hold", { hold: false });
                  invoke("start_capture");
                  return;
                }
              }
              setOrbY(Math.min(0.92, Math.max(0.08, drag.from + dy / window.innerHeight)));
            },
            onPointerUp: () => {
              const drag = orbDrag.current;
              orbDrag.current = null;
              invoke("set_hit_hold", { hold: false });
              if (drag?.mode === "move") {
                invoke("set_orb_y", { y: orbY });
                return;
              }
              if (drag?.mode === "capture") return;
              if (visRef.current === "hidden") invoke("summon_command");
              else close();
            },
            onPointerCancel: () => {
              orbDrag.current = null;
              invoke("set_hit_hold", { hold: false });
            },
          }}
        />
        <p role="status" className="sr-only">
          {thinking && !status ? "Thinking" : ""}
        </p>
      </>
    </LazyMotion>
  );
}

function TurnAnswer({ answer, complete }: { answer?: Message; complete: boolean }) {
  if (!answer) return null;
  if (answer.role === "error") return <p className="text-body text-danger">{answer.text}</p>;
  return (
    <>
      {answer.text && <Answer text={answer.text} complete={complete} />}
      {answer.status && <StatusLine text={answer.status} />}
    </>
  );
}

export default App;
