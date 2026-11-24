import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AsideOrb } from "@/components/mascot";
import { KeyRow, PrivacyList, useTrigger } from "@/components/settings/sections";
import { Button, ErrorText } from "@/components/settings/ui";

const STEPS = ["Meet Aside", "Shortcut", "Key", "Privacy", "Try it"] as const;

const SAMPLE = "Le savoir est la seule richesse qu'on ne peut pas nous voler.";

/**
 * First run (PRODUCT.md v3): the trigger, a key, what is sent where, and one try of selection and
 * capture. Shown once; Settings holds everything here afterwards.
 */
export default function Welcome() {
  const [step, setStep] = useState(0);
  const [hasKey, setHasKey] = useState(false);
  const trigger = useTrigger();
  const last = step === STEPS.length - 1;

  const finish = () => invoke("finish_welcome");
  const mood = step === 0 ? "happy" : step === 4 ? "curious" : "idle";

  return (
    <main className="welcome">
      <div className="welcome-orb">
        <AsideOrb placement="inline" size={88} mood={mood} />
      </div>

      {step === 0 && (
        <section>
          <h1>Keep working. Ask Aside.</h1>
          <p>
            Aside lives at the edge of your screen. Ask anything, or about anything you select or capture, without leaving
            what you're doing.
          </p>
        </section>
      )}

      {step === 1 && (
        <section>
          <h1>Your shortcut</h1>
          <p>Press it in any app to open Aside. You can also click the orb peeking from the right edge of the screen.</p>
          <div className="welcome-box">
            {trigger.recording ? (
              <span className="set-detail">Press your combination · Esc to cancel</span>
            ) : (
              <>
                <kbd className="set-kbd set-kbd--large">{trigger.label}</kbd>
                <Button onClick={trigger.change}>Change</Button>
              </>
            )}
          </div>
          <ErrorText>{trigger.error}</ErrorText>
        </section>
      )}

      {step === 2 && (
        <section>
          <h1>Add a key</h1>
          <p>Aside answers with your own key, so there's no account or subscription. One is enough; you can add more in Settings.</p>
          <div className="set-card">
            <KeyRow label="DeepSeek" name="deepseek" detail="Recommended: fast and inexpensive" onSaved={() => setHasKey(true)} />
            <KeyRow label="Gemini" name="gemini" detail="Or use Google's model" onSaved={() => setHasKey(true)} />
          </div>
        </section>
      )}

      {step === 3 && (
        <section>
          <h1>What is sent where</h1>
          <div className="set-card welcome-privacy">
            <PrivacyList />
          </div>
        </section>
      )}

      {step === 4 && (
        <section>
          <h1>Try it</h1>
          <ol className="welcome-try">
            <li>
              Select this sentence:
              <blockquote>{SAMPLE}</blockquote>
            </li>
            <li>
              Press <kbd className="set-kbd">{trigger.label || "your shortcut"}</kbd>, then <kbd className="set-kbd">Ctrl T</kbd> to
              translate it.
            </li>
            <li>Later, drag the orb over anything on screen to ask about it.</li>
          </ol>
        </section>
      )}

      <footer className="welcome-footer">
        <div className="welcome-dots" aria-label={`Step ${step + 1} of ${STEPS.length}`}>
          {STEPS.map((s, i) => (
            <span key={s} data-on={i === step || undefined} />
          ))}
        </div>
        <div className="flex gap-2">
          {step > 0 && <Button onClick={() => setStep(step - 1)}>Back</Button>}
          {step === 2 && !hasKey && <Button onClick={() => setStep(3)}>Skip for now</Button>}
          <Button primary onClick={() => (last ? finish() : setStep(step + 1))} autoFocus>
            {last ? "Done" : step === 0 ? "Get started" : "Continue"}
          </Button>
        </div>
      </footer>
    </main>
  );
}
