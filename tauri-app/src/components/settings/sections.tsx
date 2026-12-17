import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, ErrorText, Field, Row, Section, Segmented, Switch } from "./ui";
import { LOCAL_DEFAULT_VOICE, LOCAL_VOICES, localVoiceMeta } from "@/lib/localVoices";

const errorText = (e: unknown) => String(e).replace(/^Error: /, "");

/* ---------- Providers ---------- */

export type ProviderId =
  | "auto"
  | "openai"
  | "anthropic"
  | "gemini"
  | "grok"
  | "deepseek"
  | "openrouter"
  | "ollama"
  | "lmstudio"
  | "claude_cli"
  | "codex_cli"
  | "gemini_cli"
  | "custom";

export type AiConfig = {
  provider: ProviderId;
  model: string;
  base_url: string;
  separate_vision: boolean;
};

export type LocalAiStatus = {
  ollama_running: boolean;
  ollama_models: string[];
  lmstudio_running: boolean;
  lmstudio_models: string[];
  clis: string[];
};

type ProviderMeta = {
  id: Exclude<ProviderId, "auto">;
  label: string;
  defaultModel: string;
  placeholder: string;
  keyLink?: string;
  local?: boolean;
  cli?: boolean;
  needsUrl?: boolean;
  defaultUrl?: string;
};

export const PROVIDERS: ProviderMeta[] = [
  { id: "openrouter", label: "OpenRouter", defaultModel: "openai/gpt-4o-mini", placeholder: "sk-or-…", keyLink: "https://openrouter.ai/keys" },
  { id: "openai", label: "OpenAI", defaultModel: "gpt-4o-mini", placeholder: "sk-proj-…", keyLink: "https://platform.openai.com/api-keys" },
  { id: "anthropic", label: "Claude", defaultModel: "claude-sonnet-4-5", placeholder: "sk-ant-…", keyLink: "https://console.anthropic.com/settings/keys" },
  { id: "gemini", label: "Gemini", defaultModel: "gemini-2.5-flash", placeholder: "AIza…", keyLink: "https://aistudio.google.com/apikey" },
  { id: "grok", label: "Grok", defaultModel: "grok-3", placeholder: "xai-…", keyLink: "https://console.x.ai/" },
  { id: "deepseek", label: "DeepSeek", defaultModel: "deepseek-chat", placeholder: "sk-…", keyLink: "https://platform.deepseek.com/api_keys" },
  { id: "ollama", label: "Ollama", defaultModel: "qwen3:8b", placeholder: "http://localhost:11434/v1", local: true, needsUrl: true, defaultUrl: "http://localhost:11434/v1" },
  { id: "lmstudio", label: "LM Studio", defaultModel: "local-model", placeholder: "http://localhost:1234/v1", local: true, needsUrl: true, defaultUrl: "http://localhost:1234/v1" },
  { id: "claude_cli", label: "Claude CLI", defaultModel: "sonnet", placeholder: "", local: true, cli: true },
  { id: "codex_cli", label: "Codex CLI", defaultModel: "gpt-5-codex", placeholder: "", local: true, cli: true },
  { id: "gemini_cli", label: "Gemini CLI", defaultModel: "gemini-2.5-flash", placeholder: "", local: true, cli: true },
  { id: "custom", label: "Custom", defaultModel: "gpt-4o-mini", placeholder: "API key (optional for localhost)", needsUrl: true, defaultUrl: "https://api.example.com/v1" },
];

export function providerMeta(id: ProviderId): ProviderMeta {
  return PROVIDERS.find((p) => p.id === id) ?? PROVIDERS[0];
}

export function visibleProviders(localAi: LocalAiStatus | null, active: ProviderId): ProviderMeta[] {
  const clis = new Set(localAi?.clis ?? []);
  return PROVIDERS.filter((p) => !p.cli || clis.has(p.id) || p.id === active);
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
  const [signingIn, setSigningIn] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    setEditing(false);
    setValue("");
    setSigningIn(false);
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

  async function connectOpenRouter() {
    setError("");
    setSigningIn(true);
    try {
      await invoke("sign_in_openrouter");
      setSaved(true);
      setEditing(false);
      onSaved?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSigningIn(false);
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

  const isOpenRouter = provider === "openrouter";
  const showField = saved === false || editing;
  return (
    <>
      {isOpenRouter && !saved && (
        <Row
          label="One-click sign-in"
          detail={signingIn ? "Finish authorizing Aside in your browser" : "Connect OpenRouter without copying an API key"}
        >
          <Button primary onClick={connectOpenRouter} disabled={signingIn}>
            {signingIn ? "Waiting…" : "Connect OpenRouter"}
          </Button>
        </Row>
      )}
      <Row
        label={isOpenRouter && !saved ? "Or paste key" : label}
        detail={saved ? "Saved in Windows Credential Manager" : detail}
        stack={showField}
      >
        {saved && !editing && (
          <>
            {isOpenRouter && (
              <Button onClick={connectOpenRouter} disabled={signingIn}>
                {signingIn ? "Waiting…" : "Reconnect"}
              </Button>
            )}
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
            <Button primary={!isOpenRouter || !!saved} onClick={save} disabled={!value.trim()}>
              Save
            </Button>
            {keyLink && !saved && !isOpenRouter && (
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
  const [localAi, setLocalAi] = useState<LocalAiStatus | null>(null);
  const [probing, setProbing] = useState(false);
  const [error, setError] = useState("");

  function refreshLocalAi() {
    setProbing(true);
    invoke<LocalAiStatus>("detect_local_ai")
      .then(setLocalAi, () => {})
      .finally(() => setProbing(false));
  }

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
    refreshLocalAi();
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
  const localModels =
    config.provider === "ollama"
      ? (localAi?.ollama_models ?? [])
      : config.provider === "lmstudio"
        ? (localAi?.lmstudio_models ?? [])
        : [];
  const localRunning =
    config.provider === "ollama"
      ? localAi?.ollama_running
      : config.provider === "lmstudio"
        ? localAi?.lmstudio_running
        : undefined;

  return (
    <Section title="Model" hint="Connect OpenRouter in one click, bring any API key, or run locally with Ollama, LM Studio, or an installed CLI.">
      <div role="radiogroup" aria-label="AI provider" className="provider-bar">
        {visibleProviders(localAi, config.provider).map((p) => (
          <button
            key={p.id}
            type="button"
            role="radio"
            aria-checked={config.provider === p.id}
            className="provider-btn"
            onClick={() => {
              if (config.provider === p.id) return;
              const autoModel =
                p.id === "ollama"
                  ? (localAi?.ollama_models[0] ?? "")
                  : p.id === "lmstudio"
                    ? (localAi?.lmstudio_models[0] ?? "")
                    : "";
              const next: AiConfig = {
                ...config,
                provider: p.id,
                model: autoModel,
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

      {(config.provider === "ollama" || config.provider === "lmstudio") && (
        <Row
          label={`${meta.label} status`}
          detail={
            localRunning
              ? localModels.length > 0
                ? `Running · ${localModels.length} model${localModels.length === 1 ? "" : "s"} installed`
                : "Running · no models found yet"
              : `Not detected on ${config.provider === "ollama" ? "localhost:11434" : "localhost:1234"}`
          }
        >
          <Button onClick={refreshLocalAi} disabled={probing}>
            {probing ? "Checking…" : "Refresh"}
          </Button>
        </Row>
      )}

      {localModels.length > 0 && (
        <Row label="Installed models" stack>
          <div role="radiogroup" aria-label="Installed local models" className="provider-bar !p-0">
            {localModels.slice(0, 8).map((m) => {
              const active = (config.model || localModels[0]) === m;
              return (
                <button
                  key={m}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  className="provider-btn"
                  onClick={() => persistConfig({ ...config, model: m })}
                >
                  {m}
                </button>
              );
            })}
          </div>
        </Row>
      )}

      {meta.cli && (
        <Row
          label={`${meta.label} bridge`}
          detail="Uses your existing local CLI sign-in in read-only mode · first token takes ~1.5s"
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

/* ---------- Custom Quick Actions ---------- */

type QuickActionItem = {
  id: string;
  label: string;
  instruction: string;
  replace: boolean;
};

export function ActionsSection() {
  const [actions, setActions] = useState<QuickActionItem[]>([]);
  const [label, setLabel] = useState("");
  const [instruction, setInstruction] = useState("");
  const [replace, setReplace] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<QuickActionItem[]>("get_quick_actions").then(setActions, (e) => setError(errorText(e)));
  }, []);

  async function saveList(next: QuickActionItem[]) {
    setError("");
    try {
      const saved = await invoke<QuickActionItem[]>("set_quick_actions", { actions: next });
      setActions(saved);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function addAction() {
    const cleanLabel = label.trim();
    const cleanInst = instruction.trim();
    if (!cleanLabel || !cleanInst) return;
    const item: QuickActionItem = {
      id: `custom-${Date.now()}`,
      label: cleanLabel,
      instruction: cleanInst,
      replace,
    };
    await saveList([...actions, item]);
    setLabel("");
    setInstruction("");
    setReplace(false);
  }

  return (
    <Section
      title="Quick actions"
      hint="Shown under selected text, dropped files, or captures with Alt+1..7 shortcuts. Up to 4 custom actions."
    >
      <Row label="Built-in defaults" detail="Explain · Translate · Rewrite" />

      {actions.map((item) => (
        <Row
          key={item.id}
          label={item.label}
          detail={`${item.instruction}${item.replace ? " · auto-replaces selection" : ""}`}
        >
          <Button
            className="set-button--ghost"
            onClick={() => saveList(actions.filter((a) => a.id !== item.id))}
          >
            Remove
          </Button>
        </Row>
      ))}

      {actions.length < 4 && (
        <Row label="Add custom action" stack>
          <div className="flex w-full flex-col gap-2">
            <div className="flex w-full gap-2">
              <Field
                aria-label="Action label"
                placeholder="Label (e.g. Fix grammar)"
                value={label}
                maxLength={24}
                onChange={(e) => setLabel(e.currentTarget.value)}
                className="w-40"
              />
              <Field
                aria-label="Action instruction"
                placeholder="Prompt (e.g. Fix grammar and spelling, keep my tone)"
                value={instruction}
                onChange={(e) => setInstruction(e.currentTarget.value)}
                onKeyDown={(e) => e.key === "Enter" && addAction()}
                className="min-w-0 flex-1"
              />
            </div>
            <div className="flex items-center justify-between gap-2">
              <label className="flex items-center gap-2 text-xs text-muted">
                <Switch
                  label="Auto-replace selection"
                  checked={replace}
                  onChange={setReplace}
                />
                <span>Replace selection automatically</span>
              </label>
              <Button primary onClick={addAction} disabled={!label.trim() || !instruction.trim()}>
                Add
              </Button>
            </div>
          </div>
        </Row>
      )}

      <ErrorText>{error}</ErrorText>
    </Section>
  );
}

/* ---------- Voice ---------- */

type SttProviderId = "local" | "openai" | "groq" | "elevenlabs";
type TtsProviderId = "local" | "windows" | "openai" | "elevenlabs";

type LocalTtsStatus = {
  engine_ready: boolean;
  downloaded_voices: string[];
  active_voice_ready: boolean;
};

type TtsStateEvent = {
  state: "downloading" | "generating" | "ready" | "error";
  progress: number | null;
  voice: string;
  error?: string | null;
};

type VoiceConfig = {
  hold_to_talk: boolean;
  stt_provider: SttProviderId;
  stt_model: string;
  read_aloud: boolean;
  tts_provider: TtsProviderId;
  tts_model: string;
  tts_voice: string;
};

type SttMeta = {
  id: SttProviderId;
  label: string;
  defaultModel: string;
  placeholder?: string;
  keyLink?: string;
};

const STT_PROVIDERS: SttMeta[] = [
  { id: "local", label: "Local", defaultModel: "whisper-base" },
  {
    id: "openai",
    label: "OpenAI",
    defaultModel: "gpt-4o-mini-transcribe",
    placeholder: "sk-proj-…",
    keyLink: "https://platform.openai.com/api-keys",
  },
  {
    id: "groq",
    label: "Groq",
    defaultModel: "whisper-large-v3-turbo",
    placeholder: "gsk_…",
    keyLink: "https://console.groq.com/keys",
  },
  {
    id: "elevenlabs",
    label: "ElevenLabs",
    defaultModel: "scribe_v1",
    placeholder: "sk_…",
    keyLink: "https://elevenlabs.io/app/settings/api-keys",
  },
];

const TTS_META: Record<
  TtsProviderId,
  { defaultModel: string; defaultVoice: string; voiceLabel: string; voicePlaceholder: string; keyLink?: string; keyPlaceholder?: string }
> = {
  local: { defaultModel: "piper", defaultVoice: LOCAL_DEFAULT_VOICE, voiceLabel: "Voice", voicePlaceholder: "" },
  windows: { defaultModel: "", defaultVoice: "", voiceLabel: "Voice", voicePlaceholder: "" },
  openai: {
    defaultModel: "gpt-4o-mini-tts",
    defaultVoice: "alloy",
    voiceLabel: "Voice",
    voicePlaceholder: "alloy, ash, coral, nova, sage",
    keyLink: "https://platform.openai.com/api-keys",
    keyPlaceholder: "sk-proj-…",
  },
  elevenlabs: {
    defaultModel: "eleven_flash_v2_5",
    defaultVoice: "21m00Tcm4TlvDq8ikWAM",
    voiceLabel: "Voice ID",
    voicePlaceholder: "21m00Tcm4TlvDq8ikWAM",
    keyLink: "https://elevenlabs.io/app/settings/api-keys",
    keyPlaceholder: "sk_…",
  },
};

export function VoiceSection() {
  const [config, setConfig] = useState<VoiceConfig | null>(null);
  const [saved, setSaved] = useState<VoiceConfig | null>(null);
  const [modelReady, setModelReady] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [progress, setProgress] = useState<number | null>(null);
  const [ttsStatus, setTtsStatus] = useState<LocalTtsStatus>({
    engine_ready: false,
    downloaded_voices: [],
    active_voice_ready: false,
  });
  const [ttsDownloading, setTtsDownloading] = useState(false);
  const [ttsProgress, setTtsProgress] = useState<number | null>(null);
  const [previewPhase, setPreviewPhase] = useState<"idle" | "preparing" | "playing">("idle");
  const [error, setError] = useState("");

  function refreshLocalTtsStatus(voice?: string) {
    invoke<LocalTtsStatus>("get_local_tts_status", { voice: voice ?? null }).then(setTtsStatus, () => {});
  }

  useEffect(() => {
    invoke<VoiceConfig>("get_voice_config").then(
      (v) => {
        setConfig(v);
        setSaved(v);
        refreshLocalTtsStatus(v.tts_voice || LOCAL_DEFAULT_VOICE);
      },
      (e) => setError(errorText(e)),
    );
    invoke<{ model_ready: boolean }>("get_voice_status").then((s) => setModelReady(s.model_ready), () => {});
    const unlisteners = [
      listen<{ state: string; progress: number | null }>("voice-state", (e) => {
        if (e.payload.state === "downloading") {
          setDownloading(true);
          setProgress(e.payload.progress);
        } else {
          setDownloading(false);
          setProgress(null);
          invoke<{ model_ready: boolean }>("get_voice_status").then((s) => setModelReady(s.model_ready), () => {});
        }
      }),
      listen<TtsStateEvent>("tts-state", (e) => {
        if (e.payload.state === "downloading") {
          setTtsDownloading(true);
          setTtsProgress(e.payload.progress);
        } else {
          setTtsDownloading(false);
          setTtsProgress(null);
          refreshLocalTtsStatus(e.payload.voice);
        }
        if (e.payload.state === "error" && e.payload.error) {
          setPreviewPhase("idle");
          setError(e.payload.error);
        }
      }),
      listen("speech-playing", () => {
        setPreviewPhase((prev) => (prev === "idle" ? prev : "playing"));
      }),
      listen("speech-done", () => {
        setPreviewPhase("idle");
      }),
      listen<string>("speech-error", (e) => {
        setPreviewPhase("idle");
        if (typeof e.payload === "string" && e.payload.trim()) {
          setError(e.payload);
        }
      }),
    ];
    return () => {
      unlisteners.forEach((p) => p.then((f) => f()));
    };
  }, []);

  async function persist(next: VoiceConfig) {
    setError("");
    setConfig(next);
    try {
      await invoke("set_voice_config", { config: next });
      setSaved(next);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function downloadLocalModel() {
    setError("");
    setDownloading(true);
    try {
      await invoke("prepare_voice");
      setModelReady(true);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setDownloading(false);
      setProgress(null);
    }
  }

  async function downloadLocalVoice(voiceId: string) {
    setError("");
    setTtsDownloading(true);
    setTtsProgress(0);
    try {
      const next = await invoke<LocalTtsStatus>("prepare_local_tts", { voice: voiceId });
      setTtsStatus(next);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setTtsDownloading(false);
      setTtsProgress(null);
    }
  }

  async function testVoice() {
    if (previewPhase === "preparing") return;
    if (previewPhase === "playing") {
      await invoke("stop_speaking").catch(() => {});
      setPreviewPhase("idle");
      return;
    }
    setError("");
    setPreviewPhase("preparing");
    try {
      await invoke("speak_answer", { text: "Aside is ready to answer." });
      if (config?.tts_provider !== "local") {
        setPreviewPhase("idle");
      }
    } catch (e) {
      setError(errorText(e));
      setPreviewPhase("idle");
    }
  }

  if (!config) return <ErrorText>{error}</ErrorText>;
  const sttMeta = STT_PROVIDERS.find((p) => p.id === config.stt_provider) ?? STT_PROVIDERS[0];
  const ttsMeta = TTS_META[config.tts_provider] ?? TTS_META.local;
  const dirty =
    saved &&
    (saved.stt_model !== config.stt_model || saved.tts_model !== config.tts_model || saved.tts_voice !== config.tts_voice);
  const ttsNeedsSeparateKey =
    (config.tts_provider === "openai" || config.tts_provider === "elevenlabs") &&
    config.tts_provider !== config.stt_provider;
  const activeLocal = localVoiceMeta(config.tts_voice || LOCAL_DEFAULT_VOICE);
  const activeVoiceReady =
    ttsStatus.engine_ready && ttsStatus.downloaded_voices.includes(activeLocal.id);

  return (
    <Section
      title="Voice"
      hint="Local Whisper and Piper neural voices run natively on this PC for free. Windows is an instant zero-download fallback, or connect OpenAI, Groq, or ElevenLabs with your own key."
    >
      <Row
        label="Hold shortcut to talk"
        detail="Hold your shortcut to speak, release to send. The mic button in the bar works anytime."
      >
        <Switch
          label="Hold shortcut to talk"
          checked={config.hold_to_talk}
          onChange={(hold_to_talk) => persist({ ...config, hold_to_talk })}
        />
      </Row>

      <Row label="Speech to text">
        <Segmented
          label="Speech to text"
          value={config.stt_provider}
          onChange={(stt_provider) => persist({ ...config, stt_provider, stt_model: "" })}
          options={STT_PROVIDERS.map((p) => ({ value: p.id, label: p.label }))}
        />
      </Row>

      {config.stt_provider === "local" ? (
        <Row
          label="Local Whisper model"
          detail={
            downloading
              ? progress !== null && progress > 0
                ? `Downloading… ${Math.round(progress * 100)}%`
                : "Downloading…"
              : modelReady
                ? "Ready on this PC (57 MB · offline)"
                : "Downloads once (57 MB) on first voice question"
          }
        >
          {!modelReady && (
            <Button onClick={downloadLocalModel} disabled={downloading}>
              {downloading ? "Downloading…" : "Download"}
            </Button>
          )}
        </Row>
      ) : (
        <>
          <ProviderKeyRow
            provider={sttMeta.id}
            label={`${sttMeta.label} key`}
            placeholder={sttMeta.placeholder}
            keyLink={sttMeta.keyLink}
            detail={sttMeta.id === "openai" ? "Shared with your OpenAI model key" : undefined}
          />
          <Row label="Transcription model" detail={`Default: ${sttMeta.defaultModel}`}>
            <Field
              aria-label="Transcription model"
              placeholder={sttMeta.defaultModel}
              value={config.stt_model}
              onChange={(e) => setConfig({ ...config, stt_model: e.currentTarget.value })}
              onBlur={() => dirty && persist(config)}
              onKeyDown={(e) => e.key === "Enter" && dirty && persist(config)}
              className="w-48 text-right"
            />
          </Row>
        </>
      )}

      <Row label="Read answers aloud" detail="Automatically speaks answers to voice questions">
        <Switch
          label="Read answers aloud"
          checked={config.read_aloud}
          onChange={(read_aloud) => persist({ ...config, read_aloud })}
        />
      </Row>

      <Row label="Voice output">
        <Segmented
          label="Voice output"
          value={config.tts_provider}
          onChange={(tts_provider) => persist({ ...config, tts_provider, tts_model: "", tts_voice: "" })}
          options={[
            { value: "local", label: "Local" },
            { value: "windows", label: "Windows" },
            { value: "openai", label: "OpenAI" },
            { value: "elevenlabs", label: "ElevenLabs" },
          ]}
        />
      </Row>

      {config.tts_provider === "local" && (
        <>
          <Row
            label="Local voice model"
            detail={
              ttsDownloading
                ? ttsProgress !== null && ttsProgress > 0
                  ? `Downloading ${activeLocal.label}… ${Math.round(ttsProgress * 100)}%`
                  : `Downloading ${activeLocal.label}…`
                : activeVoiceReady
                  ? `${activeLocal.label} ready on this PC (offline)`
                  : ttsStatus.engine_ready
                    ? `Downloads ${activeLocal.label} (~60 MB) once on first use`
                    : `Downloads local engine + ${activeLocal.label} (~80 MB) once`
            }
          >
            {!activeVoiceReady && (
              <Button onClick={() => downloadLocalVoice(activeLocal.id)} disabled={ttsDownloading}>
                {ttsDownloading ? "Downloading…" : "Download"}
              </Button>
            )}
          </Row>
          <Row
            label="Voice"
            detail={`${activeLocal.label} · ${activeLocal.accent} · ${activeLocal.note}${activeVoiceReady ? " · ready offline" : ""}`}
            stack
          >
            <div role="radiogroup" aria-label="Local voice" className="provider-bar !p-0">
              {LOCAL_VOICES.map((v) => {
                const active = activeLocal.id === v.id;
                return (
                  <button
                    key={v.id}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    disabled={ttsDownloading || previewPhase === "preparing"}
                    className="provider-btn"
                    onClick={() => {
                      if (previewPhase === "playing") {
                        invoke("stop_speaking").catch(() => {});
                        setPreviewPhase("idle");
                      }
                      persist({ ...config, tts_voice: v.id });
                      refreshLocalTtsStatus(v.id);
                    }}
                  >
                    {v.label}
                  </button>
                );
              })}
            </div>
          </Row>
        </>
      )}

      {(config.tts_provider === "openai" || config.tts_provider === "elevenlabs") && (
        <>
          {ttsNeedsSeparateKey && (
            <ProviderKeyRow
              provider={config.tts_provider}
              label={`${config.tts_provider === "openai" ? "OpenAI" : "ElevenLabs"} key`}
              placeholder={ttsMeta.keyPlaceholder}
              keyLink={ttsMeta.keyLink}
              detail={config.tts_provider === "openai" ? "Shared with your OpenAI model key" : undefined}
            />
          )}
          <Row label={ttsMeta.voiceLabel} detail={`Default: ${ttsMeta.defaultVoice}`}>
            <Field
              aria-label={ttsMeta.voiceLabel}
              placeholder={ttsMeta.voicePlaceholder}
              value={config.tts_voice}
              onChange={(e) => setConfig({ ...config, tts_voice: e.currentTarget.value })}
              onBlur={() => dirty && persist(config)}
              onKeyDown={(e) => e.key === "Enter" && dirty && persist(config)}
              className="w-48 text-right"
            />
          </Row>
          <Row label="Speech model" detail={`Default: ${ttsMeta.defaultModel}`}>
            <Field
              aria-label="Speech model"
              placeholder={ttsMeta.defaultModel}
              value={config.tts_model}
              onChange={(e) => setConfig({ ...config, tts_model: e.currentTarget.value })}
              onBlur={() => dirty && persist(config)}
              onKeyDown={(e) => e.key === "Enter" && dirty && persist(config)}
              className="w-48 text-right"
            />
          </Row>
        </>
      )}

      <Row
        label="Voice preview"
        detail={
          config.tts_provider === "local"
            ? previewPhase === "playing"
              ? `Playing sample with ${activeLocal.label}`
              : previewPhase === "preparing"
                ? ttsDownloading
                  ? ttsProgress !== null && ttsProgress > 0
                    ? `Downloading ${activeLocal.label}… ${Math.round(ttsProgress * 100)}%`
                    : `Downloading ${activeLocal.label}…`
                  : `Generating sample with ${activeLocal.label}…`
                : activeVoiceReady
                  ? `Speaks locally with ${activeLocal.label}`
                  : `Downloads ${activeLocal.label} once, then speaks a sample`
            : config.tts_provider === "windows"
              ? "Uses your default Windows voice · instant offline fallback"
              : "Plays a short sample"
        }
      >
        <Button onClick={testVoice} disabled={previewPhase === "preparing" || ttsDownloading}>
          {previewPhase === "playing"
            ? "Stop"
            : previewPhase === "preparing"
              ? ttsDownloading
                ? "Downloading…"
                : "Generating…"
              : "Test voice"}
        </Button>
      </Row>

      <ErrorText>{error}</ErrorText>
    </Section>
  );
}

/* ---------- MCP Tools ---------- */

type McpTransport = "stdio" | "http";

type McpServerView = {
  id: string;
  name: string;
  transport: McpTransport;
  enabled: boolean;
  command: string;
  args: string[];
  url: string;
  allow_read_only: boolean;
  always_allowed: string[];
  has_token: boolean;
};

export function ToolsSection() {
  const [servers, setServers] = useState<McpServerView[]>([]);
  const [transport, setTransport] = useState<McpTransport>("stdio");
  const [name, setName] = useState("");
  const [command, setCommand] = useState("");
  const [argsText, setArgsText] = useState("");
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testNote, setTestNote] = useState<Record<string, string>>({});
  const [error, setError] = useState("");

  useEffect(() => {
    const load = () => invoke<McpServerView[]>("get_mcp_servers").then(setServers, (e) => setError(errorText(e)));
    load();
    const unlisten = listen("mcp-servers-changed", load);
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  async function saveServer(server: Omit<McpServerView, "has_token">, bearer?: string) {
    setError("");
    try {
      const next = await invoke<McpServerView[]>("save_mcp_server", {
        server,
        token: bearer?.trim() ? bearer.trim() : null,
      });
      setServers(next);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    }
  }

  async function addServer() {
    const args = argsText
      .split(/\s+/)
      .map((a) => a.trim())
      .filter(Boolean);
    const ok = await saveServer(
      {
        id: "",
        name,
        transport,
        enabled: true,
        command,
        args,
        url,
        allow_read_only: true,
        always_allowed: [],
      },
      transport === "http" ? token : undefined,
    );
    if (ok) {
      setName("");
      setCommand("");
      setArgsText("");
      setUrl("");
      setToken("");
    }
  }

  async function testServer(id: string) {
    setError("");
    setTestingId(id);
    try {
      const tools = await invoke<string[]>("test_mcp_server", { id });
      setTestNote((prev) => ({
        ...prev,
        [id]: tools.length
          ? `${tools.length} tool${tools.length === 1 ? "" : "s"} ready`
          : "Connected · 0 tools",
      }));
    } catch (e) {
      setTestNote((prev) => ({ ...prev, [id]: errorText(e) }));
    } finally {
      setTestingId(null);
    }
  }

  return (
    <Section
      title="Tools (MCP)"
      hint="Connect local stdio or HTTP MCP servers. Read-only tools can run automatically; writes always ask first inside the panel."
    >
      {servers.map((s) => (
        <div key={s.id} className="border-b border-line last:border-b-0">
          <Row
            label={s.name}
            detail={
              testNote[s.id] ??
              (s.transport === "stdio"
                ? `${s.command} ${s.args.join(" ")}`.trim()
                : `${s.url}${s.has_token ? " · token saved" : ""}`)
            }
          >
            <Button onClick={() => testServer(s.id)} disabled={testingId === s.id}>
              {testingId === s.id ? "Testing…" : "Test"}
            </Button>
            <Switch
              label={`Enable ${s.name}`}
              checked={s.enabled}
              onChange={(enabled) => saveServer({ ...s, enabled })}
            />
            <Button
              className="set-button--ghost"
              onClick={() => invoke<McpServerView[]>("remove_mcp_server", { id: s.id }).then(setServers, (e) => setError(errorText(e)))}
            >
              Remove
            </Button>
          </Row>
          <Row
            label="Auto-run read-only tools"
            detail={
              s.always_allowed.length > 0
                ? `Also allowed: ${s.always_allowed.join(", ")}`
                : "Write or untrusted tools always ask first"
            }
          >
            {s.always_allowed.length > 0 && (
              <Button
                className="set-button--ghost"
                onClick={() => saveServer({ ...s, always_allowed: [] })}
              >
                Reset approvals
              </Button>
            )}
            <Switch
              label={`Allow read-only tools on ${s.name}`}
              checked={s.allow_read_only}
              onChange={(allow_read_only) => saveServer({ ...s, allow_read_only })}
            />
          </Row>
        </div>
      ))}

      <Row label="Add MCP server" stack>
        <div className="flex w-full flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <Field
              aria-label="MCP server name"
              placeholder="Name (e.g. GitHub, Files)"
              value={name}
              onChange={(e) => setName(e.currentTarget.value)}
              className="min-w-0 flex-1"
            />
            <Segmented
              label="MCP transport"
              value={transport}
              onChange={setTransport}
              options={[
                { value: "stdio", label: "Local stdio" },
                { value: "http", label: "HTTP" },
              ]}
            />
          </div>
          {transport === "stdio" ? (
            <div className="flex w-full gap-2">
              <Field
                aria-label="MCP command"
                placeholder="Command (e.g. npx)"
                value={command}
                onChange={(e) => setCommand(e.currentTarget.value)}
                className="w-32"
              />
              <Field
                aria-label="MCP arguments"
                placeholder="Args (e.g. -y @modelcontextprotocol/server-github)"
                value={argsText}
                onChange={(e) => setArgsText(e.currentTarget.value)}
                onKeyDown={(e) => e.key === "Enter" && addServer()}
                className="min-w-0 flex-1"
              />
            </div>
          ) : (
            <div className="flex w-full gap-2">
              <Field
                aria-label="MCP server URL"
                placeholder="https://example.com/mcp"
                value={url}
                onChange={(e) => setUrl(e.currentTarget.value)}
                className="min-w-0 flex-1"
              />
              <Field
                type="password"
                aria-label="Optional bearer token"
                placeholder="Bearer token (optional)"
                value={token}
                onChange={(e) => setToken(e.currentTarget.value)}
                onKeyDown={(e) => e.key === "Enter" && addServer()}
                className="w-40"
              />
            </div>
          )}
          <div className="flex justify-end">
            <Button
              primary
              onClick={addServer}
              disabled={!name.trim() || (transport === "stdio" ? !command.trim() : !url.trim())}
            >
              Add server
            </Button>
          </div>
        </div>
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
  const [exported, setExported] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    const load = () => invoke<Memory>("get_memory").then(setMemory, (e) => setError(errorText(e)));
    load();
    const unlisten = listen("memory-changed", load);
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  async function exportMd() {
    setError("");
    try {
      await invoke<string>("export_memory_markdown");
      setExported(true);
      window.setTimeout(() => setExported(false), 1800);
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!memory) return <ErrorText>{error}</ErrorText>;
  return (
    <Section title="Memory" hint="Saved locally on this PC. API keys, tokens, and passwords are automatically scrubbed before saving.">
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
      <Row label={memory.entries.length > 0 ? `${memory.entries.length} remembered` : "Local file"}>
        <Button onClick={exportMd}>
          {exported ? "Exported" : "Export Markdown"}
        </Button>
        <Button onClick={() => invoke("open_memory_file").catch((e) => setError(errorText(e)))}>
          Open file
        </Button>
        {memory.entries.length > 0 && (
          <Button
            className="set-button--ghost"
            onClick={() => {
              if (window.confirm("Forget everything Aside remembers about you?")) invoke("clear_memory").catch((e) => setError(errorText(e)));
            }}
          >
            Clear all
          </Button>
        )}
      </Row>
      <ErrorText>{error}</ErrorText>
    </Section>
  );
}

/* ---------- Privacy ---------- */

const PRIVACY: [string, string][] = [
  ["Questions and selections", "Go directly to the model provider you chose, using your own key."],
  ["Screen captures", "Only the box you draw leaves your PC. Aside never watches your screen in the background."],
  ["Voice", "Local Whisper and Windows voices stay on your PC (one-time 57 MB model download from Hugging Face). Cloud voice options send audio only to the provider you pick."],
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
