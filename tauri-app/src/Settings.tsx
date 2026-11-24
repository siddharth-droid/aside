import { AboutSection, AiSection, CaptureSection, MemorySection, PrivacySection, ShortcutSection } from "@/components/settings/sections";

/** Aside's settings, in the panel's language (docs/design.md, "Settings"). */
function Settings() {
  return (
    <main className="set-page">
      <ShortcutSection />
      <AiSection />
      <CaptureSection />
      <MemorySection />
      <PrivacySection />
      <AboutSection />
    </main>
  );
}

export default Settings;
