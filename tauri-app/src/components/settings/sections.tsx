import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, ErrorText, Field, Row, Section, Segmented, Switch } from "./ui";

const errorText = (e: unknown) => String(e).replace(/^Error: /, "");

/* ---------- Providers ---------- */

export type ProviderId = "auto" | "openai" | "anthropic" | "gemini" | "grok" | "deepseek" | "openrouter" | "ollama" | "custom";

export type AiConfig = {
  provider: ProviderId;
  model: string;
  base_url: string;
  separate_vision: boolean;
};

type ProviderMeta = {
  id: Exclude<ProviderId, "auto">;
  label: string;
  defaultModel: string;
  placeholder: string;
  keyLink?: string;
  local?: boolean;
  needsUrl?: boolean;
  defaultUrl?: string;
};

export const PROVIDERS: ProviderMeta[] = [
  { id: "openai", label: "OpenAI", defaultModel: "gpt-4o-mini", placeholder: "sk-proj-…", keyLink: "https://platform.openai.com/api-keys" },
  { id: "anthropic", label: "Claude", defaultModel: "claude-sonnet-4-5", placeholder: "sk-ant-…", keyLink: "https://console.anthropic.com/settings/keys" },
  { id: "gemini", label: "Gemini", defaultModel: "gemini-2.5-flash", placeholder: "AIza…", keyLink: "https://aistudio.google.com/apikey" },
  { id: "grok", label: "Grok", defaultModel: "grok-3", placeholder: "xai-…", keyLink: "https://console.x.ai/" },
  { id: "deepseek", label: "DeepSeek", defaultModel: "deepseek-chat", placeholder: "sk-…", keyLink: "https://platform.deepseek.com/api_keys" },
  { id: "openrouter", label: "OpenRouter", defaultModel: "openai/gpt-4o-mini", placeholder: "sk-or-…", keyLink: "https://openrouter.ai/keys" },
  { id: "ollama", label: "Ollama", defaultModel: "qwen3:8b", placeholder: "http://localhost:11434/v1", local: true, needsUrl: true, defaultUrl: "http://localhost:11434/v1" },
  { id: "custom", label: "Custom", defaultModel: "gpt-4o-mini", placeholder: "API key (optional for localhost)", needsUrl: true, defaultUrl: "https://api.example.com/v1" },
];

export function providerMeta(id: ProviderId): ProviderMeta {
  return PROVIDERS.find((p) => p.id === id) ?? PROVIDERS[0];
}

/* ---------- Reusable Key Row ---------- */

export function ProviderKeyRow({
  provider,
  label,
  placeholder,
  keyLink,
  detail,
  onSaved,
}: {
  provider: string;
  label: string;
  placeholder?: string;
  keyLink?: string;
  detail?: string;
  onSaved?: () => void;
}) {
  const [saved, setSaved] = useState<boolean | null>(null);
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    setEditing(false);
    setValue("");
    setError("");
    invoke<boolean>("get_provider_key_status", { provider }).then(setSaved, (e) => setError(errorText(e)));
  }, [provider]);

  async function save() {
    setError("");
    try {
      await invoke("save_provider_key", { provider, key: value });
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
      await invoke("remove_provider_key", { provider });
      setSaved(false);
    } catch (e) {
      setError(errorText(e));
    }
  }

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
            <Button className="set-button--ghost" onClick={remove}>
              Remove
            </Button>
          </>
        )}
        {showField && (
          <div className="flex w-full gap-2">
            <Field
              type="password"
              placeholder={placeholder ?? "Paste your API key"}
              aria-label={`${label}`}
              value={value}
              onChange={(e) => setValue(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && value.trim()) save();
                if (e.key === "Escape" && saved) setEditing(false);
              }}
              className="flex-1"
            />
            <Button primary onClick={save} disabled={!value.trim()}>
              Save
            </Button>
            {keyLink && !saved && (
              <Button onClick={() => openUrl(keyLink)}>Get key</Button>
            )}
            {saved && editing && (
              <Button className="set-button--ghost" onClick={() => setEditing(false)}>
                Cancel
              </Button>
            )}
          </div>
        )}
      </Row>
      <ErrorText>{error}</ErrorText>
    </>
  );
}

/* ---------- Model & Keys ---------- */

type VisionSettings = { base_url: string; model: string };

export function ModelSection() {
  const [config, setConfig] = useState<AiConfig | null>(null);
  const [savedConfig, setSavedConfig] = useState<AiConfig | null>(null);
  const [vision, setVision] = useState<VisionSettings | null>(null);
  const [savedVision, setSavedVision] = useState<VisionSettings | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<AiConfig>("get_ai_config").then(
      (c) => {
        const normalized: AiConfig = c.provider === "auto" ? { ...c, provider: "openai" } : c;
        setConfig(normalized);
        setSavedConfig(c);
      },
      (e) => setError(errorText(e)),
    );
    invoke<VisionSettings>("get_vision_settings").then(
      (v) => {
        setVision(v);
        setSavedVision(v);
      },
      () => {},
    );
  }, []);

  async function persistConfig(next: AiConfig) {
    setError("");
    setConfig(next);
    try {
      await invoke("set_ai_config", { config: next });
      setSavedConfig(next);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function persistVision(next: VisionSettings) {
    setError("");
    setVision(next);
    try {
      await invoke("set_vision_settings", { baseUrl: next.base_url, model: next.model });
      setSavedVision(next);
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!config) return <ErrorText>{error}</ErrorText>;
  const meta = providerMeta(config.provider);
  const configDirty =
    savedConfig &&
    (savedConfig.model !== config.model || savedConfig.base_url !== config.base_url);
  const visionDirty =
    vision &&
    savedVision &&
    (savedVision.base_url !== vision.base_url || savedVision.model !== vision.model);
  const visionLocal = vision ? /localhost|127\.0\.0\.1/.test(vision.base_url) : false;

  return (
    <Section title="Model" hint="Bring any API key, or run locally with Ollama. Keys stay in Windows Credential Manager.">
      <div role="radiogroup" aria-label="AI provider" className="provider-bar">
        {PROVIDERS.map((p) => (
          <button
            key={p.id}
            type="button"
            role="radio"
            aria-checked={config.provider === p.id}
            className="provider-btn"
            onClick={() => {
              if (config.provider === p.id) return;
              const next: AiConfig = {
                ...config,
                provider: p.id,
                model: "",
                base_url: p.defaultUrl ?? "",
              };
              persistConfig(next);
            }}
          >
            {p.label}
          </button>
        ))}
      </div>

      {!meta.local && (
        <ProviderKeyRow
          provider={meta.id}
          label={`${meta.label} key`}
          placeholder={meta.placeholder}
          keyLink={meta.keyLink}
        />
      )}

      {meta.needsUrl && (
        <Row label="Endpoint" stack>
          <Field
            aria-label="Endpoint"
            placeholder={meta.defaultUrl}
            value={config.base_url}
            onChange={(e) => setConfig({ ...config, base_url: e.currentTarget.value })}
            onBlur={() => configDirty && persistConfig(config)}
            onKeyDown={(e) => e.key === "Enter" && configDirty && persistConfig(config)}
            className="w-full"
          />
        </Row>
      )}

      <Row label="Model name" detail={`Default: ${meta.defaultModel}`}>
        <Field
          aria-label="Model name"
          placeholder={meta.defaultModel}
          value={config.model}
          onChange={(e) => setConfig({ ...config, model: e.currentTarget.value })}
          onBlur={() => configDirty && persistConfig(config)}
          onKeyDown={(e) => e.key === "Enter" && configDirty && persistConfig(config)}
          className="w-44 text-right"
        />
      </Row>

      <Row
        label="Separate vision model"
        detail={
          config.separate_vision
            ? "Screen captures use the endpoint below"
            : "Off · uses your model above for screen captures"
        }
      >
        <Switch
          label="Separate vision model"
          checked={config.separate_vision}
          onChange={(separate_vision) => persistConfig({ ...config, separate_vision })}
        />
      </Row>

      {config.separate_vision && vision && (
        <>
          <Row label="Vision endpoint" stack>
            <Field
              aria-label="Vision endpoint"
              value={vision.base_url}
              onChange={(e) => setVision({ ...vision, base_url: e.currentTarget.value })}
              onBlur={() => visionDirty && persistVision(vision)}
              className="w-full"
            />
          </Row>
          <Row label="Vision model" stack>
            <div className="flex w-full gap-2">
              <Field
                aria-label="Vision model"
                value={vision.model}
                onChange={(e) => setVision({ ...vision, model: e.currentTarget.value })}
                onBlur={() => visionDirty && persistVision(vision)}
                onKeyDown={(e) => e.key === "Enter" && visionDirty && persistVision(vision)}
                className="flex-1"
              />
              {visionDirty && (
                <Button primary onClick={() => persistVision(vision)}>
                  Save
                </Button>
              )}
            </div>
          </Row>
          {!visionLocal && (
            <ProviderKeyRow provider="vision" label="Vision key" detail="For the endpoint above" />
          )}
        </>
      )}

      <ProviderKeyRow
        provider="tavily"
        label="Web search (Tavily)"
        detail="Optional · lets OpenAI-compatible models search current facts"
        keyLink="https://app.tavily.com/"
      />

      <ErrorText>{error}</ErrorText>
    </Section>
  );
}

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

/* ---------- General (Shortcut, Appearance, Language) ---------- */

type ThemePref = "system" | "light" | "dark";

export function GeneralSection() {
  const trigger = useTrigger();
  const [theme, setTheme] = useState<ThemePref>("system");
  const [language, setLanguage] = useState<string>("");
  const [savedLang, setSavedLang] = useState<string>("");
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<ThemePref>("get_theme").then(setTheme, () => {});
    invoke<string>("get_translate_language").then(
      (l) => {
        setLanguage(l);
        setSavedLang(l);
      },
      () => {},
    );
  }, []);

  async function changeTheme(next: ThemePref) {
    setTheme(next);
    setError("");
    try {
      await invoke("set_theme", { theme: next });
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function saveLanguage() {
    if (language.trim() === savedLang) return;
    setError("");
    try {
      await invoke("set_translate_language", { language });
      setSavedLang(language.trim());
    } catch (e) {
      setError(errorText(e));
    }
  }

  return (
    <Section title="General">
      <Row label="Shortcut" detail={trigger.recording ? "Press your combination · Esc to cancel" : undefined}>
        {!trigger.recording && (
          <>
            <kbd className="set-kbd">{trigger.label}</kbd>
            <Button onClick={trigger.change}>Change</Button>
          </>
        )}
      </Row>
      <ErrorText>{trigger.error}</ErrorText>

      <Row label="Appearance">
        <Segmented
          label="Appearance"
          value={theme}
          onChange={changeTheme}
          options={[
            { value: "system", label: "System" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
        />
      </Row>

      <Row label="Preferred language" detail="Used when Aside translates foreign text for you">
        <Field
          aria-label="Preferred language"
          placeholder="English"
          value={language}
          onChange={(e) => setLanguage(e.currentTarget.value)}
          onBlur={saveLanguage}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          className="w-32 text-right"
        />
      </Row>
      <ErrorText>{error}</ErrorText>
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
      <Button className="set-button--ghost" onClick={() => invoke("delete_memory_entry", { id: entry.id }).catch((e) => onError(errorText(e)))}>
        Forget
      </Button>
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
    <Section title="Memory" hint="Saved locally on this PC. Edit any line or switch it off anytime.">
      <Row label="Remember how I like answers">
        <Switch
          label="Memory"
          checked={memory.enabled}
          onChange={(enabled) => invoke("set_memory_enabled", { enabled }).catch((e) => setError(errorText(e)))}
        />
      </Row>
      {memory.entries.map((entry) => (
        <MemoryEntryRow key={entry.id} entry={entry} onError={setError} />
      ))}
      {memory.entries.length > 0 && (
        <Row label={`${memory.entries.length} remembered`}>
          <Button
            className="set-button--ghost"
            onClick={() => {
              if (window.confirm("Forget everything Aside remembers about you?")) invoke("clear_memory").catch((e) => setError(errorText(e)));
            }}
          >
            Clear all
          </Button>
        </Row>
      )}
      <ErrorText>{error}</ErrorText>
    </Section>
  );
}

/* ---------- Privacy ---------- */

const PRIVACY: [string, string][] = [
  ["Questions and selections", "Go directly to the model provider you chose, using your own key."],
  ["Screen captures", "Only the box you draw leaves your PC. Aside never watches your screen in the background."],
  ["Memory & conversations", "Memory lives in a local file. Conversations clear on New chat or quit."],
  ["Aside servers", "None. Zero accounts, zero analytics, keys stay in Windows Credential Manager."],
];

export function PrivacySection() {
  return (
    <Section title="Privacy">
      <div className="set-row set-row--stack">
        <dl className="set-privacy">
          {PRIVACY.map(([what, where]) => (
            <div key={what}>
              <dt>{what}</dt>
              <dd>{where}</dd>
            </div>
          ))}
        </dl>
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
        detail={info.available ? `Version ${info.available} is ready` : "Checks for updates automatically"}
      >
        {info.available && (
          <Button primary onClick={install} disabled={installing}>
            {installing ? "Updating…" : "Restart to update"}
          </Button>
        )}
      </Row>
      <Row label="Diagnostics log" detail="Events and errors only. Never your prompts, answers, or keys.">
        <Button onClick={() => invoke("open_log_folder").catch((e) => setError(errorText(e)))}>Open folder</Button>
      </Row>
      <ErrorText>{error}</ErrorText>
    </Section>
  );
}
