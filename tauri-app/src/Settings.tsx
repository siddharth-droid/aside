import { AboutSection, GeneralSection, MemorySection, ModelSection, PrivacySection } from "@/components/settings/sections";

function Settings() {
  return (
    <main className="set-page">
      <header className="set-header">
        <h1>Settings</h1>
        <span>Aside</span>
      </header>
      <ModelSection />
      <GeneralSection />
      <MemorySection />
      <PrivacySection />
      <AboutSection />
    </main>
  );
}

export default Settings;
