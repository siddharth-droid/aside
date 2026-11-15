import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import {
  AnimatePresence,
  LazyMotion,
  animate,
  domAnimation,
  m,
  useAnimationControls,
  useMotionValue,
  useMotionValueEvent,
  useReducedMotion,
  type AnimationPlaybackControls,
} from "motion/react";
import { Search, Settings, SquarePen } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Answer } from "@/components/popup/Answer";
import { IconButton } from "@/components/popup/IconButton";
import { ScrollArea, scrollToEnd } from "@/components/popup/ScrollArea";
import { StatusLine } from "@/components/popup/StatusLine";
import * as motion from "@/lib/motion";
import { sizeToken } from "@/lib/utils";

// `status` is progress text (e.g. a web search) shown until the answer starts streaming.
type Message = { role: "user" | "assistant" | "error"; text: string; status?: string };
type Turn = { question: string; answer?: Message };

const TOOLTIP_DELAY_MS = 500;

function toTurns(messages: Message[]): Turn[] {
  const turns: Turn[] = [];
  for (const message of messages) {
    if (message.role === "user") turns.push({ question: message.text });
    else if (turns.length) turns[turns.length - 1].answer = message;
  }
  return turns;
}

/** Reports the panel's rect to Rust, which lets clicks through the window everywhere else. */
function usePanelRect(panelRef: RefObject<HTMLElement | null>) {
  const sent = useRef("");
  return (height: number) => {
    const panel = panelRef.current;
    if (!panel) return;
    const rect = { x: panel.offsetLeft, y: panel.offsetTop, width: panel.offsetWidth, height: Math.ceil(height) };
    const key = JSON.stringify(rect);
    if (key === sent.current) return;
    sent.current = key;
    invoke("set_panel_rect", { rect });
  };
}

function App() {
  const reduceMotion = useReducedMotion();
  const panelRef = useRef<HTMLElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const seamRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);
  const hideRequest = useRef(0);

  const [messages, setMessages] = useState<Message[]>([]);
  const [input, setInput] = useState("");
  const [streaming, setStreaming] = useState(false);

  const turns = toTurns(messages);
  const expanded = turns.length > 0;
  const answered = messages.some((m) => m.role === "error" || (m.role === "assistant" && m.text));
  const placeholder = answered ? "Ask a follow-up" : "Ask anything";

  // Open and close.
  const controls = useAnimationControls();
  const reduceRef = useRef(reduceMotion);
  reduceRef.current = reduceMotion;

  function playOpen() {
    hideRequest.current++;
    controls.stop();
    if (reduceRef.current) {
      controls.set({ opacity: 0, scale: 1, y: 0 });
      controls.start({ opacity: 1, transition: motion.reduced });
    } else {
      controls.set(motion.openFrom);
      controls.start({ opacity: 1, scale: 1, y: 0, transition: motion.open });
    }
    inputRef.current?.focus();
  }

  async function playCloseThenHide() {
    const request = ++hideRequest.current;
    const transition = reduceRef.current ? motion.reduced : motion.close;
    await Promise.race([
      controls.start({ opacity: 0, transition }),
      new Promise((resolve) => setTimeout(resolve, motion.closeMs)),
    ]);
    // Shown again while closing: stay open.
    if (request === hideRequest.current) await invoke("hide_popup");
  }

  // Height: a spring drives the panel (not the window) toward the content's natural height.
  const reportRect = usePanelRect(panelRef);
  const [compactHeight] = useState(() => sizeToken("--size-bar"));
  const height = useMotionValue(compactHeight);
  const heightAnimation = useRef<AnimationPlaybackControls | null>(null);
  const targetHeight = useRef(compactHeight);
  // Content taller than the panel's max: the answer area scrolls and follows new text.
  const capped = useRef(false);
  // Overflow stays locked while the height animates, so no scrollbar appears mid-animation.
  const [resizing, setResizing] = useState(false);

  function settleHeight() {
    setResizing(false);
    reportRect(targetHeight.current);
  }

  function setTargetHeight(target: number) {
    if (target === targetHeight.current) return;
    targetHeight.current = target;
    heightAnimation.current?.stop();
    if (reduceRef.current) {
      height.jump(target);
      settleHeight();
      return;
    }
    setResizing(true);
    // While growing, clicks must already reach the area the panel is growing into.
    reportRect(Math.max(height.get(), target));
    heightAnimation.current = animate(height, target, {
      type: "spring",
      ...motion.height,
      onComplete: settleHeight,
    });
  }

  // Below the max the content stays top-anchored, so a growing panel reveals it downward.
  function followBottom() {
    const scroll = scrollRef.current;
    if (scroll && capped.current && stickToBottom.current) scrollToEnd(scroll);
  }
  useMotionValueEvent(height, "change", followBottom);

  function measure() {
    const content = contentRef.current;
    const seam = seamRef.current;
    const natural =
      expanded && content && seam ? compactHeight + seam.offsetHeight + content.offsetHeight : compactHeight;
    const max = sizeToken("--size-panel-max");
    capped.current = natural > max;
    setTargetHeight(Math.min(natural, max));
    followBottom();
  }

  useLayoutEffect(() => {
    measure();
    if (!expanded) return;
    const observer = new ResizeObserver(measure);
    if (contentRef.current) observer.observe(contentRef.current);
    return () => observer.disconnect();
  }, [expanded]);

  useEffect(() => {
    const unlisteners = [
      listen("popup-shown", playOpen),
      listen("popup-hide-request", playCloseThenHide),
      listen<{ text: string }>("ai-chunk", (e) =>
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          if (last?.role !== "assistant") return [...prev, { role: "assistant", text: e.payload.text }];
          return [...prev.slice(0, -1), { ...last, text: last.text + e.payload.text, status: undefined }];
        }),
      ),
      listen<{ text: string }>("ai-status", (e) =>
        setMessages((prev) => {
          const last = prev[prev.length - 1];
          if (last?.role !== "assistant") return [...prev, { role: "assistant", text: "", status: e.payload.text }];
          return [...prev.slice(0, -1), { ...last, status: e.payload.text }];
        }),
      ),
      listen("ai-done", () => setStreaming(false)),
      listen<{ message: string }>("ai-error", (e) => {
        setMessages((prev) => {
          // Drop a pending assistant message that only showed a status.
          const last = prev[prev.length - 1];
          const kept = last?.role === "assistant" && !last.text ? prev.slice(0, -1) : prev;
          return [...kept, { role: "error", text: e.payload.message }];
        });
        setStreaming(false);
      }),
    ];

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") playCloseThenHide();
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      unlisteners.forEach((p) => p.then((f) => f()));
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  useEffect(() => {
    if (!streaming) inputRef.current?.focus();
  }, [streaming]);

  function send() {
    const text = input.trim();
    if (!text || streaming) return;
    stickToBottom.current = true;
    setMessages((prev) => [...prev, { role: "user", text }]);
    setInput("");
    setStreaming(true);
    invoke("ask", { text });
  }

  function newChat() {
    invoke("new_chat");
    setMessages([]);
    inputRef.current?.focus();
  }

  function onUserScroll(el: HTMLDivElement) {
    stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 1;
  }

  return (
    <LazyMotion features={domAnimation} strict>
      <TooltipProvider delayDuration={TOOLTIP_DELAY_MS}>
        <m.main
          ref={panelRef}
          animate={controls}
          style={{ height }}
          className="m-gutter flex w-panel origin-top-right flex-col overflow-hidden rounded-window bg-glass-opaque text-body text-paper shadow-panel"
        >
          <div className="flex h-bar shrink-0 items-center gap-3 bg-haze px-4">
            <Search aria-hidden className="size-icon shrink-0 text-graphite" />
            <input
              ref={inputRef}
              value={input}
              onChange={(e) => setInput(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") send();
              }}
              disabled={streaming}
              placeholder={placeholder}
              aria-label={placeholder}
              autoFocus
              className="h-full min-w-0 flex-1 bg-transparent text-input text-paper caret-accent outline-none placeholder:text-graphite disabled:opacity-60"
            />
            <div className="flex gap-1">
              <IconButton label="Settings" onClick={() => invoke("open_settings_window")}>
                <Settings aria-hidden />
              </IconButton>
              <IconButton label="New chat" onClick={newChat} disabled={streaming}>
                <SquarePen aria-hidden />
              </IconButton>
            </div>
          </div>

          {/* On New chat the conversation fades while the panel shrinks back to the bar. */}
          <AnimatePresence initial={false}>
            {expanded && (
            <m.div
              key="conversation"
              exit={{ opacity: 0, transition: reduceMotion ? motion.reduced : motion.close }}
              className="flex min-h-0 flex-1 flex-col"
            >
              <div ref={seamRef} className="h-px shrink-0 bg-seam" />
              <ScrollArea viewportRef={scrollRef} locked={resizing} onUserScroll={onUserScroll}>
                <div ref={contentRef} aria-live="polite" className="px-4 pt-3 pb-4">
                  {turns.map((turn, i) => (
                    <m.section
                      key={i}
                      initial={reduceMotion ? { opacity: 0 } : motion.enterFrom}
                      animate={{ opacity: 1, y: 0 }}
                      transition={reduceMotion ? motion.reduced : motion.enter}
                      className="mt-5 first:mt-0"
                    >
                      <p className="line-clamp-2 text-meta text-graphite">{turn.question}</p>
                      <div className="mt-1">
                        <TurnAnswer answer={turn.answer} complete={!streaming || i < turns.length - 1} />
                      </div>
                    </m.section>
                  ))}
                </div>
              </ScrollArea>
            </m.div>
            )}
          </AnimatePresence>
        </m.main>
      </TooltipProvider>
    </LazyMotion>
  );
}

function TurnAnswer({ answer, complete }: { answer?: Message; complete: boolean }) {
  if (!answer) return null;
  if (answer.role === "error") return <p className="text-body text-error">{answer.text}</p>;
  return (
    <>
      {answer.text && <Answer text={answer.text} complete={complete} />}
      {answer.status && <StatusLine text={answer.status} />}
    </>
  );
}

export default App;
