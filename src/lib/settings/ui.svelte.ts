export type Section = "appearance" | "ai" | "linkedin" | "data";

/** Whether the settings dialog is open, and on which section. */
export const settings = $state<{ open: boolean; section: Section }>({ open: false, section: "appearance" });

export function openSettings(section: Section = settings.section) {
  settings.section = section;
  settings.open = true;
}
