import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AsideOrb } from "@/components/mascot";
import {
  ProviderKeyRow,
  providerMeta,
  useTrigger,
  visibleProviders,
  type AiConfig,
  type LocalAiStatus,
  type ProviderId,
} from "@/components/settings/sections";
import { Button, ErrorText, Row } from "@/components/settings/ui";

const STEPS = ["Start", "Connect", "Try it"] as const;
const SAMPLE = "Le savoir est la seule richesse qu'on ne peut pas nous voler.";

/** Minimal 3-step first run: introduce Aside, connect any model/key, try one selection. */
export default function Welcome() {
  const [step, setStep] = useState(0);
  const [provider, setProvider] = useState<ProviderId>("openrouter");
  const [hasKey, setHasKey] = useState(false);
  const [localAi, setLocalAi] = useState<LocalAiStatus | null>(null);
  const trigger = useTrigger();
  const last = step === STEPS.length - 1;
  const meta = providerMeta(provider);

  const finish = () => invoke("finish_welcome");
  const mood = step === 0 ? "happy" : step === 2 ? "curious" : "idle";

  useEffect(() => {
    invoke<LocalAiStatus>("detect_local_ai").then((detected) => {
      setLocalAi(detected);
      if (detected.ollama_running && detected.ollama_models.length > 0) {
        selectProvider("ollama", detected.ollama_models[0]);
      } else if (detected.lmstudio_running && detected.lmstudio_models.length > 0) {
        selectProvider("lmstudio", detected.lmstudio_models[0]);
      }
    }, () => {});
  }, []);

  async function selectProvider(id: Exclude<ProviderId, "auto">, explicitModel?: string) {
    setProvider(id);
    const chosen = providerMeta(id);
    const model =
      explicitModel ??
      (id === "ollama"
        ? (localAi?.ollama_models[0] ?? "")
        : id === "lmstudio"
          ? (localAi?.lmstudio_models[0] ?? "")
          : "");
    const config: AiConfig = {
      provider: id,
      model,
      base_url: chosen.defaultUrl ?? "",
      separate_vision: false,
    };
    await invoke("set_ai_config", { config }).catch(() => {});
    if (chosen.local) setHasKey(true);
  }

  return (
    <main className="welcome">
      <div className="welcome-orb">
        <AsideOrb placement="inline" size={84} mood={mood} />
      </div>

      {step === 0 && (
        <section>
          <h1>Keep working. Ask Aside.</h1>
          <p className="welcome-lede">
            Select anything or drag the orb over your screen. Aside answers right where you are, then gets out of the way.
          </p>
        </section>
      )}

      {step === 1 && (
        <section>
          <h1>Connect your model</h1>
          <p className="welcome-lede">Sign in with OpenRouter in one click, paste a key, or run locally.</p>
          <div className="set-card">
            <div role="radiogroup" aria-label="AI provider" className="provider-bar">
              {visibleProviders(localAi, provider)
                .filter((p) => p.id !== "custom")
                .map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    role="radio"
                    aria-checked={provider === p.id}
                    className="provider-btn"
                    onClick={() => selectProvider(p.id)}
                  >
                    {p.label}
                  </button>
                ))}
            </div>
            {meta.local ? (
              <div className="set-row">
                <div className="min-w-0 flex-1">
                  <div className="set-label">
                    {meta.cli
                      ? `${meta.label} (installed on this PC)`
                      : meta.id === "lmstudio"
                        ? "LM Studio (localhost:1234)"
                        : "Ollama (localhost:11434)"}
                  </div>
                  <div className="set-detail">
                    {meta.cli
                      ? "Uses your existing CLI login in read-only mode"
                      : meta.id === "lmstudio"
                        ? localAi?.lmstudio_running
                          ? `Detected · ${localAi.lmstudio_models[0] ?? "ready"}`
                          : "No key required · start LM Studio's local server to ask"
                        : localAi?.ollama_running
                          ? `Detected · ${localAi.ollama_models[0] ?? "ready"}`
                          : "No key required · runs on this computer"}
                  </div>
                </div>
              </div>
            ) : (
              <ProviderKeyRow
                provider={meta.id}
                label={`${meta.label} key`}
                placeholder={meta.placeholder}
                keyLink={meta.keyLink}
                onSaved={() => {
                  selectProvider(meta.id);
                  setHasKey(true);
                }}
              />
            )}
          </div>
        </section>
      )}

      {step === 2 && (
        <section>
          <h1>Try Aside</h1>
          <p className="welcome-lede">
            Pick a shortcut you can reach fast, then try Aside on text or your screen.
          </p>
          <div className="set-card">
            <Row
              label="Shortcut"
              detail={
                trigger.recording
                  ? "Press any key combo or mouse button (Esc cancels)"
                  : "Summons Aside from any app"
              }
            >
              <kbd className="set-kbd" data-recording={trigger.recording || undefined}>
                {trigger.recording ? "Listening…" : trigger.label || "Alt + Mouse 5"}
              </kbd>
              <Button onClick={trigger.change} disabled={trigger.recording}>
                Change
              </Button>
            </Row>

            <Row
              label="Try on text"
              detail="Select the line and press your shortcut, or open it directly to test Explain, Translate, Rewrite, and Enter."
              stack
            >
              <div className="welcome-try-sample">
                <p className="welcome-sample-text">{SAMPLE}</p>
                <Button onClick={() => invoke("summon_with_text", { text: SAMPLE }).catch(() => {})}>
                  Try it
                </Button>
              </div>
            </Row>

            <Row
              label="Try on screen"
              detail="Drag the orb or capture an area for screenshot Q&A and Show me."
            >
              <Button onClick={() => invoke("start_capture").catch(() => {})}>
                Capture screen
              </Button>
            </Row>

            <Row
              label="Voice and files"
              detail="Use the mic button to speak, or drop a PDF, image, or code file onto the orb."
            />
          </div>
          <ErrorText>{trigger.error}</ErrorText>
        </section>
      )}

      <footer className="welcome-footer">
        <div className="welcome-dots" aria-label={`Step ${step + 1} of ${STEPS.length}`}>
          {STEPS.map((s, i) => (
            <span key={s} data-on={i === step || undefined} />
          ))}
        </div>
        <div className="flex gap-2">
          {step > 0 && (
            <Button className="set-button--ghost" onClick={() => setStep(step - 1)}>
              Back
            </Button>
          )}
          {step === 1 && !hasKey && (
            <Button className="set-button--ghost" onClick={() => setStep(2)}>
              Skip
            </Button>
          )}
          <Button primary onClick={() => (last ? finish() : setStep(step + 1))} autoFocus={!last}>
            {last ? "Done" : "Continue"}
          </Button>
        </div>
      </footer>
    </main>
  );
}
