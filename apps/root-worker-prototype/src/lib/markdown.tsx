import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

export type UserLinkDisposition = "internal" | "external";

export type OpenUserLink = (
  target: string,
  disposition: UserLinkDisposition,
) => void;

type UserLinkActivation = {
  altKey: boolean;
  button: number;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
};

export function MarkdownContent({
  linkTabIndex,
  onOpenLocalFile,
  onOpenUserLink,
  text,
}: {
  linkTabIndex?: number;
  onOpenLocalFile?: (target: string) => void;
  onOpenUserLink?: OpenUserLink;
  text: string;
}) {
  return (
    <div className="markdown-content">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          a: ({ href, children, ...props }) => {
            const target = href ?? "";
            const fallbackHref = isLocalMarkdownLinkTarget(target) ? "#" : target;

            return (
              <a
                {...props}
                href={fallbackHref}
                tabIndex={linkTabIndex}
                onClick={(event) => {
                  event.preventDefault();
                  if (target) {
                    void openMarkdownLinkTarget(
                      target,
                      userLinkDispositionForActivation(event),
                      onOpenLocalFile,
                      onOpenUserLink,
                    );
                  }
                }}
                onAuxClick={(event) => {
                  if (event.button !== 1) {
                    return;
                  }
                  event.preventDefault();
                  if (target) {
                    void openMarkdownLinkTarget(
                      target,
                      "external",
                      onOpenLocalFile,
                      onOpenUserLink,
                    );
                  }
                }}
              >
                {children}
              </a>
            );
          },
          pre: ({ children }) => <pre className="markdown-code-block">{children}</pre>,
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}

async function openMarkdownLinkTarget(
  target: string,
  disposition: UserLinkDisposition,
  onOpenLocalFile?: (target: string) => void,
  onOpenUserLink?: OpenUserLink,
) {
  if (isLocalMarkdownLinkTarget(target) && onOpenLocalFile) {
    onOpenLocalFile(target);
    return;
  }

  if (isEligibleInternalUserLink(target) && onOpenUserLink) {
    onOpenUserLink(target, disposition);
    return;
  }

  if (window.codexDesktop) {
    try {
      await window.codexDesktop.openLink(target);
      return;
    } catch (error) {
      console.error("Failed to open markdown link target", target, error);
    }
  }

  if (isLocalMarkdownLinkTarget(target)) {
    return;
  }

  window.open(target, "_blank", "noopener,noreferrer");
}

export function userLinkDispositionForActivation(
  activation: UserLinkActivation,
): UserLinkDisposition {
  return activation.button === 1 ||
    activation.altKey ||
    activation.ctrlKey ||
    activation.metaKey ||
    activation.shiftKey
    ? "external"
    : "internal";
}

export function userLinkDispositionForTarget(
  target: string,
  requestedDisposition: UserLinkDisposition,
): UserLinkDisposition {
  return requestedDisposition === "internal" &&
    !isEligibleInternalUserLink(target)
    ? "external"
    : requestedDisposition;
}

export function isEligibleInternalUserLink(target: string) {
  try {
    const protocol = new URL(target).protocol.toLowerCase();
    return protocol === "http:" || protocol === "https:";
  } catch {
    return false;
  }
}

export function isLocalMarkdownLinkTarget(target: string) {
  return (
    target.startsWith("file://") ||
    target.startsWith("/") ||
    target.startsWith("~/") ||
    target.startsWith("./") ||
    target.startsWith("../") ||
    target.startsWith("\\\\") ||
    /^[A-Za-z]:[\\/]/.test(target)
  );
}
