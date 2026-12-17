import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { LazyMotion, domAnimation, useReducedMotion } from "motion/react";
import { Mic, Plus, ScanSearch, Settings, Square } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Answer } from "@/components/popup/Answer";
import { HintGroup } from "@/components/popup/Hint";
import { IconButton } from "@/components/popup/IconButton";
import { Island, type Shape, type Visibility } from "@/components/popup/Island";
import { AsideOrb } from "@/components/mascot";
import {
  AnswerActions,
  ContextCard,
  ContextPreview,
  StepBar,
  ToolApprovalBar,
  type Context,
  type QuickAction,
  type ToolApprovalRequest,
} from "@/components/popup/Context";
import { ScrollArea, scrollToEnd } from "@/components/popup/ScrollArea";
import { StatusLine } from "@/components/popup/StatusLine";
import * as motion from "@/lib/motion";
import { ORB_MOOD, isMood, type Expression, type Mood } from "@/lib/face";

type Message = { role: "user" | "assistant" | "error"; text: string; status?: string; context?: Context };
type Turn = { start: number; end: number; question: string; context?: Context; answer?: Message };
type VoicePhase = "idle" | "listening" | "downloading" | "transcribing";

const BAR = 52;
const PANEL_MAX = 480;
const SLEEP_AFTER_MS = 25_000;
const SURPRISE_SUMMONS = 3;
const SURPRISE_WINDOW_MS = 20_000;
const SURPRISE_MS = 1400;
const WINCE_MS = 1100;

function toTurns(messages: Message[]): Turn[] {
  const turns: Turn[] = [];
  for (let i = 0; i < messages.length; i++) {
    const message = messages[i];
    if (message.role === "user") {
      turns.push({ start: i, end: i + 1, question: message.text, context: message.context });
    } else if (turns.length) {
      turns[turns.length - 1].answer = message;
      turns[turns.length - 1].end = i + 1;
    }
  }
  return turns;
}

/** An answer ready to paste back: a reply wrapped in a single code block is unwrapped. */
function plainAnswer(text: string) {
  const fenced = text.trim().match(/^```[\w-]*\n([\s\S]*?)\n```$/);
  return fenced ? fenced[1] : text.trim();
}

const CAPTURE_FRESH_MS = 4000;
const DRAG_PX = 8;
const ORB_Y_DEFAULT = 0.3;
const ORB_SIZE = 64;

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
  const [context, setContext] = useState<Context | null>(null);
  const captureAt = useRef(0);
  const orbDrag = useRef<{ x: number; y: number; from: number; mode: "move" | "capture" | null } | null>(null);
  const [orbY, setOrbY] = useState(ORB_Y_DEFAULT);
  useEffect(() => {
    invoke<number>("get_orb_y").then(setOrbY, () => {});
    invoke<QuickAction[]>("get_quick_actions").then(setCustomActions, () => {});
  }, []);
  useEffect(() => {
    document.documentElement.style.setProperty("--home-orb-y", `${orbY * 100}vh`);
  }, [orbY]);
  const [steps, setSteps] = useState<{ index: number; count: number } | null>(null);
  const [guideState, setGuideState] = useState<{ guiding: boolean; checking: boolean }>({ guiding: false, checking: false });
  const [customActions, setCustomActions] = useState<QuickAction[]>([]);
  const [fileDragOver, setFileDragOver] = useState(false);
  const [approval, setApproval] = useState<ToolApprovalRequest | null>(null);
  const approvalRef = useRef<ToolApprovalRequest | null>(null);
  approvalRef.current = approval;
  const [hintWidth, setHintWidth] = useState<number | null>(null);
  const [voicePhase, setVoicePhase] = useState<VoicePhase>("idle");
  const [voiceProgress, setVoiceProgress] = useState<number | null>(null);
  const [voiceLevel, setVoiceLevel] = useState(0);
  const [readAloud, setReadAloud] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [ttsProgress, setTtsProgress] = useState<number | null>(null);

  const voicePhaseRef = useRef(voicePhase);
  voicePhaseRef.current = voicePhase;
  const readAloudRef = useRef(readAloud);
  readAloudRef.current = readAloud;
  const spokenTurnRef = useRef(false);
  const autoReplaceRef = useRef(false);
  const guideTurnRef = useRef(false);
  const guideActiveRef = useRef(false);
  guideActiveRef.current = guideState.guiding || guideState.checking || (steps !== null && steps.index >= 0);
  const audioRef = useRef<HTMLAudioElement | null>(null);

  const [vis, setVis] = useState<Visibility>("hidden");
  const visRef = useRef(vis);
  visRef.current = vis;
  const reduceRef = useRef(reduce);
  reduceRef.current = reduce;
  const timer = useRef<number | undefined>(undefined);

  const turns = toTurns(messages);
  const last = messages[messages.length - 1];
  const panelOpen = messages.some((m) => m.role === "error" || (m.role === "assistant" && m.text));
  const thinking = guideState.checking || (streaming && !(last?.role === "assistant" && last.text));
  const status = streaming && last?.role === "assistant" && !last.text ? last.status : undefined;
  const shape: Shape = panelOpen || context || approval ? "panel" : "pill";
  const done = !streaming && last?.role === "assistant" && !!last.text;
  const failed = !streaming && last?.role === "error";
  const voiceBusy = voicePhase === "downloading" || voicePhase === "transcribing";
  const voiceListening = voicePhase === "listening";
  const placeholder = voiceListening
    ? "Listening…"
    : voicePhase === "downloading"
      ? voiceProgress !== null && voiceProgress > 0
        ? `Downloading speech model… ${Math.round(voiceProgress * 100)}%`
        : "Downloading speech model…"
      : voicePhase === "transcribing"
        ? "Transcribing…"
        : context
          ? "Press Enter, or ask anything"
          : panelOpen
            ? "Ask a follow-up"
            : "Ask anything";
  const errorCount = messages.filter((m) => m.role === "error").length;
  const panelHeight = Math.min(BAR + contentHeight, PANEL_MAX);

  const messagesRef = useRef(messages);
  messagesRef.current = messages;
  const contextRef = useRef(context);
  contextRef.current = context;
  const streamingRef = useRef(streaming);
  streamingRef.current = streaming;
  const panelOpenRef = useRef(panelOpen);
  panelOpenRef.current = panelOpen;

  useEffect(() => {
    invoke<boolean>("get_read_aloud").then(setReadAloud, () => {});
  }, []);

  const expression: Expression =
    surprised
      ? "surprised"
      : voiceListening
        ? "listening"
        : voiceBusy
          ? "thinking"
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
    requestAnimationFrame(() => inputRef.current?.focus());
    timer.current = window.setTimeout(
      () => {
        if (visRef.current === "arriving") {
          setVis("open");
          inputRef.current?.focus();
        }
      },
      reduceRef.current ? motion.reducedMs : motion.arriveMs,
    );
  }

  function stopAudio() {
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current.src = "";
      audioRef.current = null;
    }
    setSpeaking(false);
  }

  function speakText(text: string) {
    setSpeaking(true);
    invoke("speak_answer", { text }).catch((e) => {
      setSpeaking(false);
      const message = String(e).replace(/^Error: /, "");
      setMessages((prev) => [...prev, { role: "error", text: message }]);
    });
  }

  function close() {
    if (voicePhaseRef.current === "listening") {
      invoke("cancel_listening").catch(() => {});
    }
    stopAudio();
    invoke("stop_speaking").catch(() => {});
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
        setSteps((prev) =>
          e.payload.count
            ? { index: prev && prev.index >= 0 ? Math.min(prev.index, e.payload.count - 1) : 0, count: e.payload.count }
            : null,
        ),
      ),
      listen<{ index: number; count: number }>("points-active", (e) => setSteps(e.payload)),
      listen<{ guiding: boolean; checking: boolean }>("ai-guiding", (e) => {
        setGuideState(e.payload);
        if (e.payload.checking) {
          setSteps(null);
          setMood(null);
          setStreaming(true);
        }
      }),
      listen<{ thumb: string }>("ai-guide-step", (e) => {
        guideTurnRef.current = true;
        stickToBottom.current = true;
        setSteps(null);
        setMood(null);
        setStreaming(true);
        setMessages((prev) => [
          ...prev,
          { role: "user", text: "Next step", context: { kind: "image", thumb: e.payload.thumb } },
        ]);
      }),
      listen("ai-guide-stopped", () => {
        guideTurnRef.current = false;
        setGuideState({ guiding: false, checking: false });
        setSteps(null);
        setStreaming(false);
        stopAudio();
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          return last?.role === "assistant" && !last.text ? prev.slice(0, -1) : prev;
        });
      }),
      listen<{ thumb: string }>("capture-ready", (e) => {
        captureAt.current = Date.now();
        setContext({ kind: "image", thumb: e.payload.thumb });
      }),
      listen<{ name: string; content: string; truncated?: boolean }>("file-ready", (e) => {
        captureAt.current = Date.now();
        setContext({
          kind: "file",
          name: e.payload.name,
          content: e.payload.content,
          truncated: e.payload.truncated,
        });
      }),
      listen<{ message: string }>("file-error", (e) => {
        setMessages((prev) => [...prev, { role: "error", text: e.payload.message }]);
      }),
      listen<{ over: boolean }>("file-drag", (e) => {
        setFileDragOver(!!e.payload.over);
      }),
      listen<QuickAction[]>("quick-actions-changed", (e) => {
        setCustomActions(e.payload ?? []);
      }),
      listen<ToolApprovalRequest>("mcp-approval-request", (e) => {
        setApproval(e.payload);
      }),
      listen("mcp-approval-cleared", () => {
        setApproval(null);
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
      listen("ai-done", () => {
        setStreaming(false);
        const latest = messagesRef.current[messagesRef.current.length - 1];
        const latestText = latest?.role === "assistant" ? latest.text.trim() : "";
        if (autoReplaceRef.current) {
          autoReplaceRef.current = false;
          spokenTurnRef.current = false;
          guideTurnRef.current = false;
          if (latestText) {
            invoke("replace_selection", { text: plainAnswer(latestText) });
            close();
            return;
          }
        }
        const shouldSpeak = (spokenTurnRef.current || guideTurnRef.current) && readAloudRef.current;
        spokenTurnRef.current = false;
        guideTurnRef.current = false;
        if (shouldSpeak && latestText) {
          speakText(plainAnswer(latestText));
        }
      }),
      listen<{ message: string }>("ai-error", (e) => {
        spokenTurnRef.current = false;
        autoReplaceRef.current = false;
        guideTurnRef.current = false;
        setGuideState({ guiding: false, checking: false });
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          const kept = last?.role === "assistant" && !last.text ? prev.slice(0, -1) : prev;
          return [...kept, { role: "error", text: e.payload.message }];
        });
        setStreaming(false);
      }),
      listen<{ state: VoicePhase; progress: number | null }>("voice-state", (e) => {
        setVoicePhase(e.payload.state);
        setVoiceProgress(e.payload.progress);
        if (e.payload.state !== "listening") setVoiceLevel(0);
      }),
      listen<number>("voice-level", (e) => {
        setVoiceLevel(Math.min(1, Math.max(0, e.payload * 8)));
      }),
      listen<{ text: string }>("voice-text", (e) => {
        const spoken = e.payload.text.trim();
        if (!spoken) return;
        sendQuestion(spoken, true);
      }),
      listen<{ message: string }>("voice-error", (e) => {
        setMessages((prev) => [...prev, { role: "error", text: e.payload.message }]);
      }),
      listen<{ read_aloud: boolean }>("voice-config-changed", (e) => {
        setReadAloud(!!e.payload.read_aloud);
      }),
      listen<{ mime: string; audio: string }>("speech-audio", (e) => {
        stopAudio();
        const audio = new Audio(`data:${e.payload.mime};base64,${e.payload.audio}`);
        audioRef.current = audio;
        setSpeaking(true);
        audio.onended = () => {
          if (audioRef.current === audio) {
            audioRef.current = null;
            setSpeaking(false);
          }
        };
        audio.onerror = () => {
          if (audioRef.current === audio) {
            audioRef.current = null;
            setSpeaking(false);
          }
        };
        audio.play().catch(() => {
          if (audioRef.current === audio) {
            audioRef.current = null;
            setSpeaking(false);
          }
        });
      }),
      listen<{ state: string; progress: number | null; error?: string | null }>("tts-state", (e) => {
        if (e.payload.state === "downloading") {
          setTtsProgress(e.payload.progress ?? 0);
        } else {
          setTtsProgress(null);
        }
      }),
      listen("speech-playing", () => {
        setSpeaking(true);
      }),
      listen("speech-stop", () => {
        stopAudio();
      }),
      listen("speech-done", () => {
        setSpeaking(false);
        setTtsProgress(null);
      }),
      listen<string>("speech-error", (e) => {
        setSpeaking(false);
        setTtsProgress(null);
        if (typeof e.payload === "string" && e.payload.trim()) {
          setMessages((prev) => [...prev, { role: "error", text: e.payload }]);
        }
      }),
    ];

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (approvalRef.current) {
          invoke("respond_mcp_approval", { id: approvalRef.current.id, decision: "deny" }).catch(() => {});
          setApproval(null);
        } else if (guideActiveRef.current) {
          invoke("stop_guide").catch(() => {});
        } else {
          close();
        }
      } else if (e.key === "Enter" && e.ctrlKey && approvalRef.current) {
        e.preventDefault();
        invoke("respond_mcp_approval", { id: approvalRef.current.id, decision: "allow" }).catch(() => {});
        setApproval(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      unlisteners.forEach((p) => p.then((f) => f()));
      window.removeEventListener("keydown", onKeyDown);
      window.clearTimeout(timer.current);
      stopAudio();
    };
  }, []);

  useEffect(() => {
    if (!streaming) inputRef.current?.focus();
  }, [streaming]);

  useEffect(() => {
    if (panelOpen) setInput("");
  }, [panelOpen]);

  useEffect(() => {
    if (!errorCount) return;
    setWincing(true);
    const t = window.setTimeout(() => setWincing(false), WINCE_MS);
    return () => window.clearTimeout(t);
  }, [errorCount]);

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

  /** Sends a question (typed or spoken), a quick action, or lets Aside infer what to do with the context. */
  function sendQuestion(rawText: string, spoken: boolean, quickAction?: QuickAction) {
    const text = quickAction ? quickAction.label : rawText.trim();
    const activeContext = contextRef.current;
    if (streamingRef.current || (!text && !activeContext)) return;
    stopAudio();
    invoke("stop_speaking").catch(() => {});
    spokenTurnRef.current = spoken;
    autoReplaceRef.current = !!(quickAction?.replace && activeContext?.kind === "text");
    guideTurnRef.current = false;
    setGuideState({ guiding: false, checking: false });
    setSteps(null);
    stickToBottom.current = true;
    setMessages((prev) => [...prev, { role: "user", text, context: activeContext ?? undefined }]);
    setMood(null);
    if (spoken || quickAction || panelOpenRef.current || activeContext) setInput("");
    setStreaming(true);
    invoke("ask", {
      text: quickAction ? "" : text,
      selection: activeContext?.kind === "text" ? activeContext.text : null,
      fileName: activeContext?.kind === "file" ? activeContext.name : null,
      fileContent: activeContext?.kind === "file" ? activeContext.content : null,
      action: quickAction ? quickAction.instruction : null,
      replace: quickAction ? quickAction.replace : false,
      withImage: activeContext?.kind === "image",
    });
    setContext(null);
  }

  function send() {
    sendQuestion(input, false);
  }

  const availableActions: QuickAction[] = context
    ? [
        { id: "explain", label: "Explain", instruction: "explain", replace: false },
        { id: "translate", label: "Translate", instruction: "translate", replace: false },
        ...(context.kind !== "image"
          ? [{ id: "rewrite", label: "Rewrite", instruction: "rewrite", replace: false }]
          : []),
        ...customActions,
      ]
    : [];

  const lastTurn = turns[turns.length - 1];
  const lastAnswer = done && lastTurn?.answer?.role === "assistant" ? lastTurn.answer.text : null;
  const canReplace = !!lastAnswer && lastTurn?.context?.kind === "text";

  function step(delta: number) {
    emitTo("pointer", "points-step", { delta }).catch(() => {});
  }

  function stopGuide() {
    invoke("stop_guide").catch(() => {});
  }

  function copyAnswer() {
    if (lastAnswer) navigator.clipboard.writeText(plainAnswer(lastAnswer)).catch(() => {});
  }

  function toggleSpeak() {
    if (speaking) {
      stopAudio();
      invoke("stop_speaking").catch(() => {});
    } else if (lastAnswer) {
      speakText(plainAnswer(lastAnswer));
    }
  }

  function replaceSelection() {
    if (!canReplace || !lastAnswer) return;
    invoke("replace_selection", { text: plainAnswer(lastAnswer) });
    close();
  }

  function removeTurn(turn: Turn) {
    setMessages((prev) => [...prev.slice(0, turn.start), ...prev.slice(turn.end)]);
    if (turn.context?.kind === "image") {
      invoke("clear_pending_image").catch(() => {});
    }
    inputRef.current?.focus();
  }

  function newChat() {
    stopAudio();
    invoke("stop_speaking").catch(() => {});
    guideTurnRef.current = false;
    setGuideState({ guiding: false, checking: false });
    setSteps(null);
    invoke("new_chat");
    setMessages([]);
    setContext(null);
    setMood(null);
    inputRef.current?.focus();
  }

  function toggleVoice() {
    if (voiceListening) {
      invoke("stop_listening").catch(() => {});
    } else {
      invoke("start_listening").catch(() => {});
    }
  }

  function onUserScroll(el: HTMLDivElement) {
    stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 1;
  }

  const bar = (
    <div className="flex h-full items-center gap-2 pr-3 pl-4">
      <input
        ref={inputRef}
        value={voiceListening || voiceBusy ? "" : input}
        onChange={(e) => setInput(e.currentTarget.value)}
        onKeyDown={(e) => {
          const key = e.key.toLowerCase();
          if (e.key === "Enter" && e.ctrlKey) {
            e.preventDefault();
            replaceSelection();
          } else if (e.key === "Enter") {
            send();
          } else if (e.ctrlKey && (e.key === "ArrowDown" || e.key === "ArrowUp") && steps && steps.index >= 0) {
            e.preventDefault();
            step(e.key === "ArrowDown" ? 1 : -1);
          } else if (e.altKey && !e.ctrlKey && !e.metaKey && /^[1-7]$/.test(e.key) && availableActions.length > 0) {
            const picked = availableActions[Number(e.key) - 1];
            if (picked) {
              e.preventDefault();
              sendQuestion("", false, picked);
            }
          } else if (e.ctrlKey && e.shiftKey && key === "c" && lastAnswer) {
            e.preventDefault();
            copyAnswer();
          }
        }}
        disabled={streaming || voiceListening || voiceBusy}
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
      {voiceListening && (
        <span className="voice-bars" aria-hidden="true">
          {[0.65, 1, 0.7].map((weight, i) => (
            <span
              key={i}
              style={{
                height: reduce ? "8px" : `${Math.round(4 + Math.min(1, voiceLevel * weight) * 12)}px`,
              }}
            />
          ))}
        </span>
      )}
      <HintGroup active={vis === "open"} onWidth={setHintWidth}>
        <IconButton
          label={voiceListening ? "Stop listening" : "Ask by voice"}
          onClick={toggleVoice}
          disabled={streaming || voiceBusy}
          className={voiceListening ? "bg-fill-strong text-title" : undefined}
        >
          {voiceListening ? <Square aria-hidden /> : <Mic aria-hidden />}
        </IconButton>
        <IconButton label="Capture screen" onClick={() => invoke("start_capture")}>
          <ScanSearch aria-hidden />
        </IconButton>
        {messages.length > 0 && (
          <IconButton label="New chat" onClick={newChat} disabled={streaming}>
            <Plus aria-hidden />
          </IconButton>
        )}
        <IconButton label="Settings" onClick={() => invoke("open_settings_window")}>
          <Settings aria-hidden />
        </IconButton>
      </HintGroup>
    </div>
  );

  const content = (
    <ScrollArea viewportRef={scrollRef} locked={moving} onUserScroll={onUserScroll}>
      <div ref={contentRef} aria-live="polite" className="island-content">
        <div className="island-sheet">
          {turns.map((turn, i) => (
            <section key={i} className="mt-5 first:mt-0">
              {turn.context && (
                <div className="mb-1.5">
                  <ContextPreview
                    context={turn.context}
                    lines={2}
                    onRemove={
                      turn.context.kind === "image" && turn.answer?.role === "error" && !streaming
                        ? () => removeTurn(turn)
                        : undefined
                    }
                  />
                </div>
              )}
              {turn.question && <p className="line-clamp-2 text-meta text-faint">{turn.question}</p>}
              <div className="mt-2">
                <TurnAnswer answer={turn.answer} complete={!streaming || i < turns.length - 1} />
              </div>
            </section>
          ))}
          {approval && (
            <ToolApprovalBar
              request={approval}
              onDecision={(decision) => {
                invoke("respond_mcp_approval", { id: approval.id, decision }).catch(() => {});
                setApproval(null);
              }}
            />
          )}
          {(lastAnswer || guideState.checking) && (steps || guideState.checking) && (
            <StepBar
              index={steps?.index ?? 0}
              count={steps?.count ?? 0}
              guiding={guideState.guiding}
              checking={guideState.checking}
              onStep={step}
              onStop={stopGuide}
            />
          )}
          {lastAnswer && (
            <AnswerActions
              onCopy={copyAnswer}
              onReplace={canReplace ? replaceSelection : undefined}
              speaking={speaking}
              onSpeak={toggleSpeak}
            />
          )}
          {context && (
            <ContextCard
              context={context}
              actions={!input.trim() && !streaming ? availableActions : undefined}
              onAction={(action) => sendQuestion("", false, action)}
              onRemove={() => {
                if (context.kind === "image") {
                  invoke("clear_pending_image").catch(() => {});
                }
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
          panelRadius={20}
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
            ) : ttsProgress !== null && speaking ? (
              <p role="status" className="orb-caption">
                {ttsProgress > 0
                  ? `Downloading voice… ${Math.round(ttsProgress * 100)}%`
                  : "Downloading voice…"}
              </p>
            ) : null
          }
        />
        {/* Aside's home: docked half past the screen edge, out beside the panel when summoned. */}
        <AsideOrb
          placement="edge"
          top={`${orbY * 100}%`}
          size={ORB_SIZE}
          mood={fileDragOver ? "screenshot" : vis === "hidden" ? "idle" : ORB_MOOD[expression]}
          docked={!fileDragOver && (vis === "hidden" || vis === "closing")}
          look={dark ? "ink" : "paper"}
          boxProps={{
            "data-hit": true,
            role: "button",
            "aria-label": vis === "hidden" ? "Open Aside" : "Close Aside",
            onPointerDown: (e) => {
              orbDrag.current = { x: e.clientX, y: e.clientY, from: orbY, mode: null };
              e.currentTarget.setPointerCapture(e.pointerId);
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
          {voiceListening
            ? "Listening"
            : voicePhase === "downloading"
              ? "Downloading speech model"
              : voicePhase === "transcribing"
                ? "Transcribing"
                : thinking && !status
                  ? "Thinking"
                  : ""}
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
