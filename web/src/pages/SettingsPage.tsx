/** Placeholder; T13 fills it. `tab` is the `$tab` route param. */
export function SettingsPage({ tab }: { tab: string }) {
  return (
    <div className="flex-1 min-w-0 m-2" data-prr="settings.content" data-tab={tab}>
      <span data-text="secondary" data-prr="settings.placeholder">Settings: {tab}</span>
    </div>
  );
}
