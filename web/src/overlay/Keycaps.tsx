import { displayKeys } from "../keys/registry";

/** `g s` becomes two caps, `$mod+K` one (`Ctrl K` / `⌘K`), `Shift+T` one (`⇧T`). */
export function keyPresses(keys: string): string[] {
  return keys.split(" ").map((press) => displayKeys(press));
}

/** One keycap per key press; `prefix` is the data-prr path of the parent (`<prefix>.key`). */
export function Keycaps({ keys, prefix }: { keys: string; prefix: string }) {
  return (
    <>
      {keyPresses(keys).map((k, i) => (
        <span key={i} className="kbd" data-ui="keycap" data-prr={`${prefix}.key`}>
          {k}
        </span>
      ))}
    </>
  );
}
