import { invoke } from "@tauri-apps/api/core";

export type KeyStatus = "keyring" | "environment" | "none";
export type ProviderKind = "anthropic" | "ollama" | "lm_studio" | "custom";
export type ProviderConfig = { kind: ProviderKind; base_url: string; model: string };

export const PROVIDERS: Record<ProviderKind, { label: string; url: string }> = {
  anthropic: { label: "Claude (Anthropic)", url: "" },
  ollama: { label: "Ollama", url: "http://localhost:11434" },
  lm_studio: { label: "LM Studio", url: "http://localhost:1234" },
  custom: { label: "Other Anthropic-compatible API", url: "https://…" },
};

/** The saved provider and its key, shared by the settings dialog and the tailoring panel. */
export const ai = $state<{ provider: ProviderConfig; keyStatus: KeyStatus }>({
  provider: { kind: "anthropic", base_url: "", model: "" },
  keyStatus: "none",
});

export function providerName(): string {
  const { kind } = ai.provider;
  return kind === "anthropic" ? "Claude" : kind === "custom" ? "the custom provider" : PROVIDERS[kind].label;
}

export async function loadKeyStatus() {
  try { ai.keyStatus = await invoke<KeyStatus>("api_key_status"); }
  catch (e) { ai.keyStatus = "none"; throw e; }
}

export async function loadAi() {
  ai.provider = await invoke<ProviderConfig>("get_ai_provider");
  await loadKeyStatus();
}
