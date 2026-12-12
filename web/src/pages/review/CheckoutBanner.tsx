import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { dismissBanner, isBannerDismissed, useCheckoutStatus } from "../../api/checkout";

/**
 * "Reading from the API only" (banners.html): shown on the review page when the PR's AI runs get no worktree.
 * Dismissed per PR in localStorage; it comes back for a PR only after the key is cleared.
 */
export function CheckoutBanner({ prKey }: { prKey: string }) {
  const status = useCheckoutStatus(prKey).data;
  // The dismissal is read once per PR; `gone` holds the key the user just dismissed.
  const [gone, setGone] = useState<string | null>(null);
  if (!status || status.mode !== "api") return null;
  if (gone === prKey || isBannerDismissed(prKey)) return null;
  const raw = status.reason ?? "No local checkout";
  const reason = raw.charAt(0).toUpperCase() + raw.slice(1);
  return (
    <div className="banner info" data-ui="banner" data-tone="info" role="status" data-prr="review.checkout-banner">
      <div className="t flex-1 min-w-0" data-prr="review.checkout-banner.text">
        <b className="block" data-prr="review.checkout-banner.title">Reading from the API only</b>
        <span data-prr="review.checkout-banner.body">{reason}. Whole-file context and project tools are off.</span>
      </div>
      <div className="acts flex items-center gap-2 flex-none" data-prr="review.checkout-banner.actions">
        <button
          type="button"
          className="btn sm"
          data-ui="button"
          data-size="sm"
          aria-label="Dismiss for this PR"
          onClick={() => {
            dismissBanner(prKey);
            setGone(prKey);
          }}
          data-prr="review.checkout-banner.actions.dismiss"
        >
          Dismiss
        </button>
        <Link
          to="/settings/$tab"
          params={{ tab: "repos" }}
          className="btn sm primary"
          data-ui="button"
          data-variant="primary"
          data-size="sm"
          data-prr="review.checkout-banner.actions.main"
        >
          Set up checkout
        </Link>
      </div>
    </div>
  );
}
