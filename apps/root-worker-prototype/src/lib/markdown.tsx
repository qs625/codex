import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import ReactMarkdown, { type Components, type ExtraProps } from "react-markdown";
import remarkGfm from "remark-gfm";

import { ZoomableImage } from "../components/ZoomableImage";
import { useI18n } from "../i18n/react";
import "../i18n/catalogs/conversation";

type UserLinkDisposition = "internal" | "external";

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

const MarkdownImageBasePathContext = createContext<string | null>(null);
const MarkdownLinkContext = createContext<{
  readOnlySource: boolean;
  linkTabIndex?: number;
  onOpenLocalFile?: (target: string) => void;
  onOpenUserLink?: OpenUserLink;
}>({ readOnlySource: false });

// Component types must survive parent renders: annotation observes child-list
// changes, so remounting unchanged Markdown creates a render/mutation loop.
const markdownComponents: Components = {
  a: MarkdownLink,
  pre: MarkdownCodeBlock,
  img: MarkdownImageRenderer,
};

export function MarkdownImageBasePathProvider({
  basePath,
  children,
}: {
  basePath: string | null;
  children: ReactNode;
}) {
  return (
    <MarkdownImageBasePathContext.Provider value={basePath}>
      {children}
    </MarkdownImageBasePathContext.Provider>
  );
}

export function MarkdownContent({
  readOnlySource = false,
  imageBasePath,
  linkTabIndex,
  onOpenLocalFile,
  onOpenUserLink,
  restrictImagesToAltText = false,
  inline = false,
  text,
}: {
  readOnlySource?: boolean;
  imageBasePath?: string | null;
  linkTabIndex?: number;
  onOpenLocalFile?: (target: string) => void;
  onOpenUserLink?: OpenUserLink;
  /**
   * Render every image as its alt text instead of loading it. Used by the task
   * detail view, where model-authored content must never trigger a remote
   * request or resize the narrow panel.
   */
  restrictImagesToAltText?: boolean;
  /**
   * Render without a block wrapper, for content that must live inside a
   * heading or other phrasing context. Paragraphs become fragments so the
   * result is valid inline markup.
   */
  inline?: boolean;
  text: string;
}) {
  const contextImageBasePath = useContext(MarkdownImageBasePathContext);
  const resolvedImageBasePath = imageBasePath ?? contextImageBasePath;
  const components = useMemo(() => {
    let next = markdownComponents;
    if (restrictImagesToAltText) {
      next = {
        ...next,
        img: MarkdownImageAltText,
        // GFM renders task-list items with a checkbox <input>. The task
        // detail is read-only, so drop the control and keep the text as an
        // ordinary list item.
        input: MarkdownTaskListCheckbox,
      };
    }
    if (inline) {
      next = {
        ...next,
        p: MarkdownInlineFragment,
        h1: MarkdownInlineFragment,
        h2: MarkdownInlineFragment,
        h3: MarkdownInlineFragment,
        h4: MarkdownInlineFragment,
        h5: MarkdownInlineFragment,
        h6: MarkdownInlineFragment,
        blockquote: MarkdownInlineFragment,
        ul: MarkdownInlineFragment,
        ol: MarkdownInlineFragment,
        li: MarkdownInlineFragment,
        pre: MarkdownInlineFragment,
        table: MarkdownInlineFragment,
        thead: MarkdownInlineFragment,
        tbody: MarkdownInlineFragment,
        tr: MarkdownInlineFragment,
        td: MarkdownInlineFragment,
        th: MarkdownInlineFragment,
        hr: MarkdownInlineEmpty,
      };
    }
    return next;
  }, [restrictImagesToAltText, inline]);

  const body = (
    <ReactMarkdown
      skipHtml={readOnlySource}
      remarkPlugins={[remarkGfm]}
      components={components}
    >
      {text}
    </ReactMarkdown>
  );

  return (
    <MarkdownImageBasePathContext.Provider value={resolvedImageBasePath}>
      <MarkdownLinkContext.Provider
        value={{ readOnlySource, linkTabIndex, onOpenLocalFile, onOpenUserLink }}
      >
        {inline ? (
          <span className="markdown-content markdown-content-inline">
            {body}
          </span>
        ) : (
          <div className="markdown-content">{body}</div>
        )}
      </MarkdownLinkContext.Provider>
    </MarkdownImageBasePathContext.Provider>
  );
}

// Image replacement for restricted rendering: the alt text is the only thing
// shown, and no <img> is emitted, so nothing is fetched.
function MarkdownImageAltText({ alt }: { alt?: string }) {
  return <span className="markdown-image-alt-text">{alt ?? ""}</span>;
}

function MarkdownTaskListCheckbox() {
  return null;
}

// Block-level Markdown is flattened to a fragment in inline mode: the result
// must be valid phrasing content when it lives inside a heading.
function MarkdownInlineFragment({ children }: { children?: ReactNode }) {
  return <>{children}</>;
}

function MarkdownInlineEmpty() {
  return null;
}

function MarkdownLink({
  node,
  href,
  children,
  ...props
}: ComponentProps<"a"> & ExtraProps) {
  const { readOnlySource, linkTabIndex, onOpenLocalFile, onOpenUserLink } =
    useContext(MarkdownLinkContext);
  if (readOnlySource) return <span>{children}</span>;
  const target = href ?? "";
  // react-markdown blanks unsafe protocols (`javascript:`, `data:`, `file:`)
  // to "". Rendering an empty href would still let a middle click or the
  // context menu navigate the current document, so drop the anchor entirely.
  if (!target) return <span>{children}</span>;
  const fallbackHref = isLocalMarkdownLinkTarget(target) ? "#" : target;
  const isImageOnlyLink =
    node?.children.length === 1 &&
    node.children[0]?.type === "element" &&
    node.children[0].tagName === "img";

  if (isImageOnlyLink) {
    return (
      <span className="markdown-image-link" title={props.title}>
        {children}
      </span>
    );
  }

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
        if (event.button !== 1) return;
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
}

function MarkdownCodeBlock({ children }: ComponentProps<"pre">) {
  return <pre className="markdown-code-block">{children}</pre>;
}

function MarkdownImageRenderer({
  alt,
  src,
}: {
  alt?: string;
  src?: string | Blob;
}) {
  const { readOnlySource } = useContext(MarkdownLinkContext);
  const basePath = useContext(MarkdownImageBasePathContext);
  if (readOnlySource) return <span>{alt}</span>;
  return (
    <MarkdownImage
      alt={alt ?? ""}
      basePath={basePath}
      target={typeof src === "string" ? src : ""}
    />
  );
}

type MarkdownImageErrorKey = "imageUrlUnsupported" | "imageNeedsWorkspace" | "imageLoadFailed"
  | "imageDisplayFailed" | "imageTypeUnsupported" | "imageNotFile" | "imageTooLarge"
  | "imageMismatch" | "imageNotFound" | "imageReadFailed" | "imageInvalidTarget";
type MarkdownImageState =
  | { status: "loading" }
  | { status: "ready"; src: string }
  | { status: "error"; key: MarkdownImageErrorKey; detail?: string; code?: string };

export function markdownImageTargetKind(
  target: string,
): "remote" | "local" | "unsupported" {
  const trimmed = target.trim();
  if (!trimmed) {
    return "unsupported";
  }
  if (/^[A-Za-z]:[\\/]/.test(trimmed) || /^\\\\[^\\]+\\[^\\]+/.test(trimmed)) {
    return "local";
  }
  try {
    const protocol = new URL(trimmed).protocol.toLowerCase();
    if (protocol === "http:" || protocol === "https:") {
      return "remote";
    }
    if (protocol === "file:") {
      return "local";
    }
    return "unsupported";
  } catch {
    return "local";
  }
}

function MarkdownImage({
  alt,
  basePath,
  target,
}: {
  alt: string;
  basePath: string | null;
  target: string;
}) {
  const { t } = useI18n("conversation");
  const kind = markdownImageTargetKind(target);
  const objectUrlRef = useRef<string | null>(null);
  const [state, setState] = useState<MarkdownImageState>(() =>
    kind === "remote"
      ? { status: "ready", src: target }
      : { status: "loading" },
  );

  useEffect(() => {
    if (kind === "remote") {
      setState({ status: "ready", src: target });
      return;
    }
    if (kind === "unsupported") {
      setState({
        status: "error",
        key: "imageUrlUnsupported",
      });
      return;
    }
    if (!basePath) {
      setState({
        status: "error",
        key: "imageNeedsWorkspace",
      });
      return;
    }

    let cancelled = false;
    setState({ status: "loading" });
    void window.codexDesktop
      .readMarkdownImage({ target, cwd: basePath })
      .then((result) => {
        if (cancelled) {
          return;
        }
        if (!result.ok) {
          const keys = {
            unsupportedType: "imageTypeUnsupported", notFile: "imageNotFile",
            tooLarge: "imageTooLarge", contentMismatch: "imageMismatch",
            notFound: "imageNotFound", readFailed: "imageReadFailed", invalidTarget: "imageInvalidTarget",
          } as const;
          setState({
            status: "error",
            key: keys[result.error.code as keyof typeof keys] ?? "imageLoadFailed",
            detail: result.error.message,
            code: result.error.code,
          });
          return;
        }
        const objectUrl = URL.createObjectURL(
          new Blob([result.image.bytes], { type: result.image.mimeType }),
        );
        objectUrlRef.current = objectUrl;
        setState({ status: "ready", src: objectUrl });
      })
      .catch(() => {
        if (!cancelled) {
          setState({
            status: "error",
            key: "imageLoadFailed",
          });
        }
      });

    return () => {
      cancelled = true;
      objectUrlRef.current = releaseMarkdownImageObjectUrl(
        objectUrlRef.current,
      );
    };
  }, [basePath, kind, target]);

  const label = alt.trim() || t("markdownImage");
  if (state.status === "error") {
    return (
      <span className="markdown-image-failure" role="img" aria-label={label}>
        <span className="markdown-image-alt">{label}</span>
        <span className="markdown-image-error" title={state.detail} data-error-code={state.code}>{t(state.key)}</span>
      </span>
    );
  }
  if (state.status === "loading") {
    return (
      <span
        className="markdown-image-loading"
        role="img"
        aria-label={t("loading", { name: label })}
      >
        {label}
      </span>
    );
  }
  return (
    <ZoomableImage
      className="markdown-image"
      src={state.src}
      alt={alt}
      onError={() => {
        objectUrlRef.current = releaseMarkdownImageObjectUrl(
          objectUrlRef.current,
        );
        setState({
          status: "error",
          key: "imageDisplayFailed",
        });
      }}
    />
  );
}

export function releaseMarkdownImageObjectUrl(
  objectUrl: string | null,
  revoke: (url: string) => void = URL.revokeObjectURL.bind(URL),
) {
  if (objectUrl) {
    revoke(objectUrl);
  }
  return null;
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
