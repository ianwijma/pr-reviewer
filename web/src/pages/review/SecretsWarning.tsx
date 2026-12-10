import { useSecrets } from "../../api/ai";

/**
 * Amber warning at the top of the PR screen when the diff seems to contain committed credentials (C18, decision 127).
 * Lists file:line and the kind of hit, never a value.
 */
export function SecretsWarning({ prKey }: { prKey: string }) {
  const hits = useSecrets(prKey).data;
  if (!Array.isArray(hits) || hits.length === 0) return null;
  return (
    <div className="banner warn secrets" role="alert" data-ui="banner" data-tone="warn" data-prr="review.secrets">
      <div className="t" data-prr="review.secrets.text">
        <b className="block" data-prr="review.secrets.title">This PR seems to contain committed credentials</b>
        <span className="block" data-prr="review.secrets.note">They are masked before the AI sees them. Check them and rotate any real key.</span>
        <ul data-prr="review.secrets.list">
          {hits.map((h) => (
            <li key={`${h.path}:${h.line}:${h.kind}`} data-prr="review.secrets.item">
              {h.path}:{h.line} <span data-text="secondary" data-prr="review.secrets.item.kind">({h.kind})</span>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
