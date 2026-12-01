import { useI18n } from "../i18n/react";
import type { AuthFailure } from "../types";

// Non-blocking notice for a permanent credential failure. It rides the existing
// `error-banner` styling, tells the user sign-in expired, and offers a single
// re-login action that opens the existing Settings surface.
export function AuthFailureBanner({
  failure,
  onSignIn,
  onDismiss,
}: {
  failure: AuthFailure;
  onSignIn: () => void;
  onDismiss: () => void;
}) {
  const { t } = useI18n("app");
  const detail = failure.message.trim();
  return (
    <div
      className="error-banner auth-failure-banner"
      role="region"
      aria-label={t("authExpiredTitle")}
    >
      <div className="auth-failure-banner-text">
        <strong role="status">{t("authExpiredTitle")}</strong>
        <span>
          {detail.length > 0
            ? t("authExpiredDetail", { detail })
            : t("authExpiredDetailNoReason")}
        </span>
      </div>
      <div className="auth-failure-banner-actions">
        <button type="button" onClick={onSignIn}>
          {t("authExpiredSignIn")}
        </button>
        <button type="button" onClick={onDismiss}>
          {t("authExpiredDismiss")}
        </button>
      </div>
    </div>
  );
}
