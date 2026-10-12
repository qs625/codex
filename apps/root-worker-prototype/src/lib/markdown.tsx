import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

export function MarkdownContent({
  linkTabIndex,
  onOpenLocalFile,
  text,
}: {
  linkTabIndex?: number;
  onOpenLocalFile?: (target: string) => void;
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
                    void openMarkdownLinkTarget(target, onOpenLocalFile);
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
  onOpenLocalFile?: (target: string) => void,
) {
  if (isLocalMarkdownLinkTarget(target) && onOpenLocalFile) {
    onOpenLocalFile(target);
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

function isLocalMarkdownLinkTarget(target: string) {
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
