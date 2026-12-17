export type LocalVoice = {
  id: string;
  label: string;
  accent: string;
  note: string;
};

export const LOCAL_DEFAULT_VOICE = "en_US-lessac-medium";

export const LOCAL_VOICES: LocalVoice[] = [
  { id: "en_US-lessac-medium", label: "Lessac", accent: "US", note: "Clear, natural" },
  { id: "en_US-amy-medium", label: "Amy", accent: "US", note: "Warm, friendly" },
  { id: "en_US-ryan-medium", label: "Ryan", accent: "US", note: "Calm, crisp" },
  { id: "en_US-kristin-medium", label: "Kristin", accent: "US", note: "Balanced, clear" },
  { id: "en_GB-alba-medium", label: "Alba", accent: "UK", note: "Soft, warm" },
  { id: "en_GB-cori-medium", label: "Cori", accent: "UK", note: "Expressive, clear" },
];

export function localVoiceMeta(id: string): LocalVoice {
  return LOCAL_VOICES.find((v) => v.id === id) ?? LOCAL_VOICES[0];
}
