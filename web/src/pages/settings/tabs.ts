/** The eight settings tabs in sidebar order (keys 1 to 8). `slug` is the `$tab` route param. */
export const SETTINGS_TABS = [
  { slug: "accounts", label: "Accounts" },
  { slug: "ai", label: "AI engines" },
  { slug: "repos", label: "Repos and checkout" },
  { slug: "review", label: "Review" },
  { slug: "appearance", label: "Appearance" },
  { slug: "keyboard", label: "Keyboard" },
  { slug: "disclosure", label: "Disclosure" },
  { slug: "data", label: "Data" },
] as const;

export type SettingsSlug = (typeof SETTINGS_TABS)[number]["slug"];
