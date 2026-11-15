import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// Temporary: keeps Settings readable until it is restyled.
const control = "rounded-small border bg-haze px-2 py-0.5 focus-visible:outline-2 focus-visible:outline-accent";

// An API key stored in Windows Credential Manager. `name` selects the
// `get_<name>_key_status`, `save_<name>_key` and `remove_<name>_key` commands.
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

      <KeySection title="DeepSeek API key" name="deepseek" />
      <KeySection title="Tavily API key (web search)" name="tavily" />
    </main>
  );
}

export default Settings;
