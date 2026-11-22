import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Select, SelectContent, SelectItem, SelectItemIndicator, SelectLabel, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { CheckIcon, ChevronDownIcon } from "lucide-react";

const control = "rounded-small border bg-haze px-2 py-0.5 focus-visible:outline-2 focus-visible:outline-accent";

function KeySection({ title, name }: { title: string; name: string }) {
  const [keySaved, setKeySaved] = useState<boolean | null>(null);
  const [replacing, setReplacing] = useState(false);
  const [keyInput, setKeyInput] = useState("");
  const [keyError, setKeyError] = useState("");

  useEffect(() => {
    invoke<boolean>(`get_${name}_key_status`).then(setKeySaved, (e) => setKeyError(String(e)));
  }, [name]);

  async function saveKey() {
    setKeyError("");
    try {
      await invoke(`save_${name}_key`, { key: keyInput });
      setKeyInput("");
      setKeySaved(true);
      setReplacing(false);
    } catch (e) {
      setKeyError(String(e));
    }
  }

  async function removeKey() {
    setKeyError("");
    try {
      await invoke(`remove_${name}_key`);
      setKeySaved(false);
    } catch (e) {
      setKeyError(String(e));
    }
  }

  return (
    <>
      <p className="mt-2">{title}</p>
      {keySaved && !replacing ? (
        <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
          <strong className="font-semibold">Key saved</strong>
          <button className={control} onClick={() => setReplacing(true)}>Replace</button>
          <button className={control} onClick={removeKey}>Remove</button>
        </div>
      ) : (
        keySaved !== null && (
          <div style={{ display: "flex", gap: 8 }}>
            <input
              type="password"
              value={keyInput}
              onChange={(e) => setKeyInput(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") saveKey();
              }}
              className={`${control} flex-1`}
            />
            <button className={control} onClick={saveKey}>Save</button>
          </div>
        )
      )}
      {keyError && <p className="text-error">{keyError}</p>}
    </>
  );
}

type Provider = "auto" | "deepseek" | "gemini";

const providers: { value: Provider; label: string }[] = [
  { value: "auto", label: "Automatic" },
  { value: "deepseek", label: "DeepSeek" },
  { value: "gemini", label: "Gemini" },
];

function ProviderSection() {
  const [provider, setProvider] = useState<Provider | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<Provider>("get_provider").then(setProvider, (e) => setError(String(e)));
  }, []);

  async function change(next: Provider | null) {
    if (!next || next === provider) return;
    const previous = provider;
    setProvider(next);
    setError("");
    try {
      await invoke("set_provider", { provider: next });
    } catch (e) {
      setProvider(previous);
      setError(String(e));
    }
  }

  return (
    <>
      <Select<Provider> value={provider} onValueChange={change} disabled={provider === null}>
        <SelectLabel className="mt-2 block">AI provider</SelectLabel>
        <SelectTrigger className={`${control} flex items-center justify-between gap-2 text-left data-open:bg-seam`}>
          <SelectValue />
          <ChevronDownIcon aria-hidden className="size-4 text-paper/60" />
        </SelectTrigger>
        <SelectContent
          sideOffset={4}
          className="w-(--anchor-width) rounded-small border bg-glass-opaque p-1 text-paper shadow-tip outline-none transition-opacity duration-100 data-starting-style:opacity-0 data-ending-style:opacity-0"
        >
          {providers.map((p) => (
            <SelectItem
              key={p.value}
              value={p.value}
              className="flex cursor-default items-center justify-between rounded-small px-2 py-0.5 outline-none data-highlighted:bg-haze"
            >
              {p.label}
              <SelectItemIndicator>
                <CheckIcon aria-hidden className="size-4 text-accent" />
              </SelectItemIndicator>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      {provider === "auto" && <p className="text-paper/70">Uses DeepSeek when it has a key, otherwise Gemini.</p>}
      {error && <p className="text-error">{error}</p>}
    </>
  );
}

type VisionSettings = { base_url: string; model: string };

const VISION_PRESETS: { label: string; base_url: string; model: string }[] = [
  { label: "Qwen3-VL (DashScope)", base_url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1", model: "qwen3-vl-plus" },
  { label: "OpenRouter", base_url: "https://openrouter.ai/api/v1", model: "qwen/qwen3-vl-235b-a22b-instruct" },
  { label: "Ollama (local)", base_url: "http://localhost:11434/v1", model: "qwen3-vl" },
];

/** The OpenAI-compatible endpoint that answers questions about screen captures. */
function VisionSection() {
  const [settings, setSettings] = useState<VisionSettings | null>(null);
  const [saved, setSaved] = useState<VisionSettings | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<VisionSettings>("get_vision_settings").then(
      (v) => {
        setSettings(v);
        setSaved(v);
      },
      (e) => setError(String(e)),
    );
  }, []);

  async function save(next: VisionSettings) {
    setError("");
    try {
      await invoke("set_vision_settings", { baseUrl: next.base_url, model: next.model });
      setSettings(next);
      setSaved(next);
    } catch (e) {
      setError(String(e));
    }
  }

  if (!settings) return error ? <p className="text-error">{error}</p> : null;
  const dirty = saved && (saved.base_url !== settings.base_url || saved.model !== settings.model);
  return (
    <>
      <p className="mt-4 font-semibold">Screen captures</p>
      <p className="text-paper/70">Drag the orb over anything on screen to ask about it. Captures go to this vision model.</p>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
        {VISION_PRESETS.map((preset) => (
          <button key={preset.label} className={control} onClick={() => save({ base_url: preset.base_url, model: preset.model })}>
            {preset.label}
          </button>
        ))}
      </div>
      <label className="mt-1">Endpoint</label>
      <input
        value={settings.base_url}
        onChange={(e) => setSettings({ ...settings, base_url: e.currentTarget.value })}
        className={control}
        spellCheck={false}
      />
      <label>Model</label>
      <div style={{ display: "flex", gap: 8 }}>
        <input
          value={settings.model}
          onChange={(e) => setSettings({ ...settings, model: e.currentTarget.value })}
          className={`${control} flex-1`}
          spellCheck={false}
        />
        {dirty && (
          <button className={control} onClick={() => save(settings)}>
            Save
          </button>
        )}
      </div>
      {error && <p className="text-error">{error}</p>}
      <KeySection title="Vision model API key (not needed for a local model)" name="vision" />
    </>
  );
}

type MemoryEntry = { id: number; text: string; kind: string; confirmed: string };
type Memory = { enabled: boolean; entries: MemoryEntry[] };

function MemoryRow({ entry, onError }: { entry: MemoryEntry; onError: (message: string) => void }) {
  const [text, setText] = useState(entry.text);
  useEffect(() => setText(entry.text), [entry.text]);

  async function commit() {
    if (text.trim() === entry.text) return;
    try {
      await invoke("update_memory_entry", { id: entry.id, text });
    } catch (e) {
      onError(String(e));
    }
  }

  return (
    <li style={{ display: "flex", gap: 8, alignItems: "center" }}>
      <input
        value={text}
        aria-label={`Memory: ${entry.text}`}
        title={`${entry.kind === "preference" ? "How you like answers" : "About you"} · last confirmed ${entry.confirmed}`}
        onChange={(e) => setText(e.currentTarget.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
        }}
        className={`${control} min-w-0 flex-1`}
      />
      <button className={control} onClick={() => invoke("delete_memory_entry", { id: entry.id }).catch((e) => onError(String(e)))}>
        Forget
      </button>
    </li>
  );
}

/** Everything Aside remembers, in plain sentences: edit, forget, or turn memory off. */
function MemorySection() {
  const [memory, setMemory] = useState<Memory | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    const load = () => invoke<Memory>("get_memory").then(setMemory, (e) => setError(String(e)));
    load();
    const unlisten = listen("memory-changed", load);
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  if (!memory) return error ? <p className="text-error">{error}</p> : null;
  return (
    <>
      <p className="mt-4 font-semibold">Memory</p>
      <label style={{ display: "flex", alignItems: "center", gap: 8 }}>
        <input
          type="checkbox"
          checked={memory.enabled}
          onChange={(e) =>
            invoke("set_memory_enabled", { enabled: e.currentTarget.checked }).catch((err) => setError(String(err)))
          }
        />
        Remember how I like answers and what I work on
      </label>
      <p className="text-paper/70">
        Kept only on this computer and sent to the model with your questions. Aside learns from your conversations after you
        start a new chat or step away for a while.
      </p>
      {memory.entries.length ? (
        <>
          <ul className="flex flex-col gap-1.5">
            {memory.entries.map((entry) => (
              <MemoryRow key={entry.id} entry={entry} onError={setError} />
            ))}
          </ul>
          <div>
            <button
              className={control}
              onClick={() => {
                if (window.confirm("Forget everything Aside remembers about you?")) invoke("clear_memory").catch((e) => setError(String(e)));
              }}
            >
              Forget everything
            </button>
          </div>
        </>
      ) : (
        <p className="text-paper/70">Nothing remembered yet.</p>
      )}
      {error && <p className="text-error">{error}</p>}
    </>
  );
}

function Settings() {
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
      setError(String(e));
    }
  }

  return (
    <main className="flex flex-col gap-2 p-4">
      <p>Trigger</p>
      <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
        <strong className="font-semibold">{recording ? "Press your combo... (Esc to cancel)" : label}</strong>
        {!recording && <button className={control} onClick={change}>Change</button>}
      </div>
      {error && <p className="text-error">{error}</p>}

      <ProviderSection />
      <KeySection title="DeepSeek API key" name="deepseek" />
      <KeySection title="Gemini API key" name="gemini" />
      <KeySection title="Tavily API key (web search)" name="tavily" />

      <VisionSection />
      <MemorySection />
    </main>
  );
}

export default Settings;
