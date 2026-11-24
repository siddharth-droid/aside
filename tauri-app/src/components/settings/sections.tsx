import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, ErrorText, Field, Row, Section, Segmented, Switch } from "./ui";

const errorText = (e: unknown) => String(e).replace(/^Error: /, "");

/* ---------- Shortcut ---------- */

export function useTrigger() {
  const [label, setLabel] = useState("");
  const [recording, setRecording] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<string>("get_trigger").then(setLabel);
    const unlisteners = [
      listen<{ label: string; error: string | null }>("trigger-recorded", (e) => {
        setLabel(e.payload.label);
        setError(e.payload.error ?? "");
        setRecording(false);
      }),
      listen<{ message: string }>("trigger-record-error", (e) => setError(e.payload.message)),
      listen("trigger-record-cancelled", () => {
        setError("");
        setRecording(false);
      }),
    ];
    return () => unlisteners.forEach((p) => p.then((f) => f()));
  }, []);

  async function change() {
    setError("");
    try {
      await invoke("start_recording");
      setRecording(true);
    } catch (e) {
      setError(errorText(e));
    }
  }

  return { label, recording, error, change };
}

export function ShortcutSection() {
  const trigger = useTrigger();
  return (
    <Section title="Shortcut" hint="Press it anywhere to open Aside, or click the orb at the edge of the screen.">
      <Row label="Open Aside" detail={trigger.recording ? "Press your combination · Esc to cancel" : undefined}>
        {!trigger.recording && (
          <>
            <kbd className="set-kbd">{trigger.label}</kbd>
            <Button onClick={trigger.change}>Change</Button>
          </>
        )}
      </Row>
      <ErrorText>{trigger.error}</ErrorText>
    </Section>
  );
}

/* ---------- Keys ---------- */

const KEY_LINKS: Record<string, string> = {
  deepseek: "https://platform.deepseek.com/api_keys",
  gemini: "https://aistudio.google.com/apikey",
  tavily: "https://app.tavily.com/",
};

/** One API key: saved status, or a field to paste it. Keys live in Windows Credential Manager. */
export function KeyRow({ label, name, detail, onSaved }: { label: string; name: string; detail?: string; onSaved?: () => void }) {
  const [saved, setSaved] = useState<boolean | null>(null);
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<boolean>(`get_${name}_key_status`).then(setSaved, (e) => setError(errorText(e)));
  }, [name]);

  async function save() {
    setError("");
    try {
      await invoke(`save_${name}_key`, { key: value });
      setValue("");
      setSaved(true);
      setEditing(false);
      onSaved?.();
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function remove() {
    setError("");
    try {
      await invoke(`remove_${name}_key`);
      setSaved(false);
    } catch (e) {
      setError(errorText(e));
    }
  }

  const link = KEY_LINKS[name];
  const showField = saved === false || editing;
  return (
    <>
      <Row
        label={label}
        detail={saved ? "Saved in Windows Credential Manager" : detail}
        stack={showField}
      >
        {saved && !editing && (
          <>
            <Button onClick={() => setEditing(true)}>Replace</Button>
            <Button onClick={remove}>Remove</Button>
          </>
        )}
        {showField && (
          <div className="flex w-full gap-2">
            <Field
              type="password"
              placeholder="Paste your key"
              aria-label={`${label} key`}
              value={value}
              onChange={(e) => setValue(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") save();
                if (e.key === "Escape" && saved) setEditing(false);
              }}
              className="flex-1"
            />
            <Button primary onClick={save} disabled={!value.trim()}>
              Save
            </Button>
            {link && !saved && <Button onClick={() => openUrl(link)}>Get a key</Button>}
          </div>
        )}
      </Row>
      <ErrorText>{error}</ErrorText>
    </>
  );
}

/* ---------- AI provider ---------- */

type Provider = "auto" | "deepseek" | "gemini";

export function AiSection() {
  const [provider, setProvider] = useState<Provider | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<Provider>("get_provider").then(setProvider, (e) => setError(errorText(e)));
  }, []);

  async function change(next: Provider) {
    if (next === provider) return;
    const previous = provider;
    setProvider(next);
    setError("");
    try {
      await invoke("set_provider", { provider: next });
    } catch (e) {
      setProvider(previous);
      setError(errorText(e));
    }
  }

  return (
    <Section title="Answers" hint="Bring your own key. Aside has no account and no server of its own.">
      <Row label="Model" detail={provider === "auto" ? "DeepSeek when it has a key, otherwise Gemini" : undefined}>
        <Segmented
          label="Model"
          value={provider}
          onChange={change}
          options={[
            { value: "auto", label: "Automatic" },
            { value: "deepseek", label: "DeepSeek" },
            { value: "gemini", label: "Gemini" },
          ]}
        />
      </Row>
      <ErrorText>{error}</ErrorText>
      <KeyRow label="DeepSeek" name="deepseek" detail="Recommended: fast and inexpensive" />
      <KeyRow label="Gemini" name="gemini" />
      <KeyRow label="Tavily" name="tavily" detail="Optional: web search for current facts" />
      <LanguageRow />
    </Section>
  );
}

/** The language "Translate" goes into. Empty means: your preferred language if Aside knows it, else English. */
function LanguageRow() {
  const [language, setLanguage] = useState<string | null>(null);
  const [saved, setSaved] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<string>("get_translate_language").then(
      (l) => {
        setLanguage(l);
        setSaved(l);
      },
      (e) => setError(errorText(e)),
    );
  }, []);

  async function save() {
    if (language === null || language.trim() === saved) return;
    setError("");
    try {
      await invoke("set_translate_language", { language });
      setSaved(language.trim());
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (language === null) return <ErrorText>{error}</ErrorText>;
  return (
    <>
      <Row label="Translate to" detail="Leave empty to use the language Aside remembers for you, or English">
        <Field
          aria-label="Translate to"
          placeholder="English"
          value={language}
          onChange={(e) => setLanguage(e.currentTarget.value)}
          onBlur={save}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          className="w-36"
        />
      </Row>
      <ErrorText>{error}</ErrorText>
    </>
  );
}

/* ---------- Screen captures ---------- */

type VisionSettings = { base_url: string; model: string };

const VISION_PRESETS = [
  { value: "dashscope", label: "Qwen3-VL", base_url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1", model: "qwen3-vl-plus" },
  { value: "openrouter", label: "OpenRouter", base_url: "https://openrouter.ai/api/v1", model: "qwen/qwen3-vl-235b-a22b-instruct" },
  { value: "ollama", label: "Ollama (local)", base_url: "http://localhost:11434/v1", model: "qwen3-vl" },
] as const;

export function CaptureSection() {
  const [settings, setSettings] = useState<VisionSettings | null>(null);
  const [saved, setSaved] = useState<VisionSettings | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<VisionSettings>("get_vision_settings").then(
      (v) => {
        setSettings(v);
        setSaved(v);
      },
      (e) => setError(errorText(e)),
    );
  }, []);

  async function save(next: VisionSettings) {
    setError("");
    try {
      await invoke("set_vision_settings", { baseUrl: next.base_url, model: next.model });
      setSettings(next);
      setSaved(next);
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!settings) return <ErrorText>{error}</ErrorText>;
  const preset = VISION_PRESETS.find((p) => p.base_url === saved?.base_url && p.model === saved?.model)?.value ?? null;
  const dirty = saved && (saved.base_url !== settings.base_url || saved.model !== settings.model);
  const local = /localhost|127\.0\.0\.1/.test(settings.base_url);
  return (
    <Section
      title="Screen captures"
      hint="Drag the orb over anything on screen, or press the capture button, to ask about it. Only the part you draw is sent."
    >
      <Row label="Vision model">
        <Segmented
          label="Vision model"
          value={preset}
          onChange={(value) => {
            const p = VISION_PRESETS.find((x) => x.value === value)!;
            save({ base_url: p.base_url, model: p.model });
          }}
          options={VISION_PRESETS.map((p) => ({ value: p.value, label: p.label }))}
        />
      </Row>
      <Row label="Endpoint" stack>
        <Field
          aria-label="Endpoint"
          value={settings.base_url}
          onChange={(e) => setSettings({ ...settings, base_url: e.currentTarget.value })}
          className="w-full"
        />
      </Row>
      <Row label="Model name" stack>
        <div className="flex w-full gap-2">
          <Field
            aria-label="Model name"
            value={settings.model}
            onChange={(e) => setSettings({ ...settings, model: e.currentTarget.value })}
            onKeyDown={(e) => e.key === "Enter" && dirty && save(settings)}
            className="flex-1"
          />
          {dirty && (
            <Button primary onClick={() => save(settings)}>
              Save
            </Button>
          )}
        </div>
      </Row>
      <ErrorText>{error}</ErrorText>
      {!local && <KeyRow label="Vision key" name="vision" detail="For the endpoint above" />}
    </Section>
  );
}

/* ---------- Memory ---------- */

type MemoryEntry = { id: number; text: string; kind: string; confirmed: string };
type Memory = { enabled: boolean; entries: MemoryEntry[] };

function MemoryEntryRow({ entry, onError }: { entry: MemoryEntry; onError: (message: string) => void }) {
  const [text, setText] = useState(entry.text);
  useEffect(() => setText(entry.text), [entry.text]);

  async function commit() {
    if (text.trim() === entry.text) return;
    try {
      await invoke("update_memory_entry", { id: entry.id, text });
    } catch (e) {
      onError(errorText(e));
    }
  }

  return (
    <div className="set-row">
      <Field
        aria-label={`Memory: ${entry.text}`}
        title={`${entry.kind === "preference" ? "How you like answers" : "About you"} · last confirmed ${entry.confirmed}`}
        value={text}
        onChange={(e) => setText(e.currentTarget.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        className="set-field--plain min-w-0 flex-1"
      />
      <Button onClick={() => invoke("delete_memory_entry", { id: entry.id }).catch((e) => onError(errorText(e)))}>Forget</Button>
    </div>
  );
}

export function MemorySection() {
  const [memory, setMemory] = useState<Memory | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    const load = () => invoke<Memory>("get_memory").then(setMemory, (e) => setError(errorText(e)));
    load();
    const unlisten = listen("memory-changed", load);
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  if (!memory) return <ErrorText>{error}</ErrorText>;
  return (
    <Section
      title="Memory"
      hint="Aside learns from a conversation after you start a new chat or step away for a while. Edit any line, or forget it."
    >
      <Row label="Remember how I like answers and what I work on">
        <Switch
          label="Memory"
          checked={memory.enabled}
          onChange={(enabled) => invoke("set_memory_enabled", { enabled }).catch((e) => setError(errorText(e)))}
        />
      </Row>
      {memory.entries.map((entry) => (
        <MemoryEntryRow key={entry.id} entry={entry} onError={setError} />
      ))}
      {memory.entries.length > 0 ? (
        <Row label={`${memory.entries.length} remembered`}>
          <Button
            onClick={() => {
              if (window.confirm("Forget everything Aside remembers about you?")) invoke("clear_memory").catch((e) => setError(errorText(e)));
            }}
          >
            Forget everything
          </Button>
        </Row>
      ) : (
        <Row label="Nothing remembered yet" />
      )}
      <ErrorText>{error}</ErrorText>
    </Section>
  );
}

/* ---------- Privacy ---------- */

const PRIVACY: [string, string][] = [
  ["Your question, and any text you had selected", "goes to the answer model you chose (DeepSeek or Gemini), with your key."],
  ["A capture", "is only the part of the screen you draw. It goes to your vision model, with your follow-up questions about it. Aside never looks at your screen on its own."],
  ["Web searches", "go to Tavily, only if you added a Tavily key."],
  ["Memory", "stays in a file on this computer and goes along with your questions. When a conversation ends, it is sent once more with that conversation to your answer model, which updates what Aside remembers. You can turn this off."],
  ["Conversations", "are kept only until you start a new chat or quit."],
  ["Your keys", "are stored in Windows Credential Manager. There is no Aside account, server or analytics."],
];

export function PrivacyList() {
  return (
    <dl className="set-privacy">
      {PRIVACY.map(([what, where]) => (
        <div key={what}>
          <dt>{what}</dt>
          <dd>{where}</dd>
        </div>
      ))}
    </dl>
  );
}

export function PrivacySection() {
  return (
    <Section title="What is sent where">
      <div className="set-row set-row--stack">
        <PrivacyList />
      </div>
    </Section>
  );
}

/* ---------- About and updates ---------- */

type UpdateInfo = { current: string; available: string | null };

export function AboutSection() {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<UpdateInfo>("get_update_info").then(setInfo, () => {});
    const unlisten = listen<string>("update-available", (e) => setInfo((i) => (i ? { ...i, available: e.payload } : i)));
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  async function install() {
    setError("");
    setInstalling(true);
    try {
      await invoke("install_update");
    } catch (e) {
      setError(errorText(e));
      setInstalling(false);
    }
  }

  if (!info) return null;
  return (
    <Section title="About">
      <Row
        label={`Aside ${info.current}`}
        detail={info.available ? `Version ${info.available} is ready` : "Checks for updates on its own"}
      >
        {info.available && (
          <Button primary onClick={install} disabled={installing}>
            {installing ? "Updating…" : "Restart to update"}
          </Button>
        )}
      </Row>
      <ErrorText>{error}</ErrorText>
    </Section>
  );
}
