import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AsideOrb } from "@/components/mascot";
import { PROVIDERS, ProviderKeyRow, providerMeta, useTrigger, type AiConfig, type ProviderId } from "@/components/settings/sections";
import { Button } from "@/components/settings/ui";

const STEPS = ["Start", "Connect", "Try it"] as const;
const SAMPLE = "Le savoir est la seule richesse qu'on ne peut pas nous voler.";

/** Minimal 3-step first run: introduce Aside, connect any model/key, try one selection. */
export default function Welcome() {
  const [step, setStep] = useState(0);
  const [provider, setProvider] = useState<ProviderId>("openai");
  const [hasKey, setHasKey] = useState(false);
  const trigger = useTrigger();
  const last = step === STEPS.length - 1;
  const meta = providerMeta(provider);

  const finish = () => invoke("finish_welcome");
  const mood = step === 0 ? "happy" : step === 2 ? "curious" : "idle";

  async function selectProvider(id: Exclude<ProviderId, "auto">) {
    setProvider(id);
    const chosen = providerMeta(id);
    const config: AiConfig = {
      provider: id,
      model: "",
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
          <p className="welcome-lede">Use any key you already have, or pick Ollama to stay completely local.</p>
          <div className="set-card">
            <div role="radiogroup" aria-label="AI provider" className="provider-bar">
              {PROVIDERS.slice(0, 7).map((p) => (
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
                  <div className="set-label">Ollama (localhost:11434)</div>
                  <div className="set-detail">No key required · runs on this computer</div>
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
          <h1>Try it once</h1>
          <p className="welcome-lede">
            Select the line below, press <kbd className="set-kbd">{trigger.label || "Alt + Mouse 5"}</kbd>, and hit <kbd className="set-kbd">Enter</kbd>.
          </p>
          <p className="welcome-sample">{SAMPLE}</p>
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
          <Button primary onClick={() => (last ? finish() : setStep(step + 1))} autoFocus>
            {last ? "Done" : "Continue"}
          </Button>
        </div>
      </footer>
    </main>
  );
}
