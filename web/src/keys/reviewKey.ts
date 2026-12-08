/** The pr_key of the open review screen (`/pr/<encoded key>`), or undefined elsewhere (B1). */
export function reviewPrKey(pathname: string): string | undefined {
  if (!pathname.startsWith("/pr/")) return undefined;
  const raw = pathname.slice("/pr/".length).split("/")[0];
  if (!raw) return undefined;
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}
