import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { MarkdownContent } from "../lib/markdown";
import { localeStore } from "../i18n";

type HarnessSnapshot = {
  createCount: number;
  imageCount: number;
  lightboxCount: number;
  linkedImageAnchorCount: number;
  loadingCount: number;
  readCount: number;
  readPayloads: Array<{ cwd: string; target: string }>;
  revokeCount: number;
  revokedUrls: string[];
  sources: string[];
};

type HarnessApi = {
  setLocale: (locale: "en" | "zh-CN") => void;
  rerenderParent: () => void;
  setBasePath: (basePath: string) => void;
  setMounted: (mounted: boolean) => void;
  setTarget: (target: string) => void;
  snapshot: () => HarnessSnapshot;
};

declare global {
  interface Window {
    markdownImageHarness: HarnessApi;
  }
}

const pngBytes = Uint8Array.from([
  137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1,
  0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84,
  8, 215, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0,
  0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
]).buffer;
const originalCreateObjectUrl = URL.createObjectURL.bind(URL);
const originalRevokeObjectUrl = URL.revokeObjectURL.bind(URL);
const readPayloads: Array<{ cwd: string; target: string }> = [];
const revokedUrls: string[] = [];
let createCount = 0;

URL.createObjectURL = (blob) => {
  createCount += 1;
  return originalCreateObjectUrl(blob);
};
URL.revokeObjectURL = (url) => {
  revokedUrls.push(url);
  originalRevokeObjectUrl(url);
};

Object.assign(window, {
  codexDesktop: {
    readMarkdownImage: async (payload: { cwd: string; target: string }) => {
      readPayloads.push(payload);
      if (payload.target.includes("missing")) {
        return {
          ok: false as const,
          error: { code: "notFound" as const, message: "Image missing." },
        };
      }
      const bytes = payload.target.includes("bad")
        ? Uint8Array.from([1, 2, 3]).buffer
        : pngBytes.slice(0);
      return {
        ok: true as const,
        image: {
          path: `${payload.cwd}/${payload.target}`,
          name: payload.target,
          mimeType: "image/png" as const,
          byteSize: bytes.byteLength,
          bytes,
        },
      };
    },
  },
});

function Harness() {
  const [, setParentRender] = useState(0);
  const [basePath, setBasePath] = useState("/tmp/project-a");
  const [mounted, setMounted] = useState(true);
  const [target, setTarget] = useState("images/one.png");
  const markdown = [
    `![First](${target})`,
    "![Second](images/two.png)",
    "[![Remote](https://example.invalid/remote.png)](https://example.invalid/docs)",
  ].join("\n\n");

  window.markdownImageHarness = {
    setLocale: (locale) => { localeStore.setPreference(locale); },
    rerenderParent: () => setParentRender((value) => value + 1),
    setBasePath,
    setMounted,
    setTarget,
    snapshot: () => ({
      createCount,
      imageCount: document.querySelectorAll(".markdown-image").length,
      lightboxCount: document.querySelectorAll(".image-lightbox").length,
      linkedImageAnchorCount: document.querySelectorAll(
        "a .markdown-image",
      ).length,
      loadingCount: document.querySelectorAll(".markdown-image-loading").length,
      readCount: readPayloads.length,
      readPayloads: [...readPayloads],
      revokeCount: revokedUrls.length,
      revokedUrls: [...revokedUrls],
      sources: Array.from(
        document.querySelectorAll<HTMLImageElement>(".markdown-image"),
        (image) => image.src,
      ),
    }),
  };

  return mounted ? (
    <MarkdownContent imageBasePath={basePath} text={markdown} />
  ) : (
    <div data-testid="markdown-unmounted" />
  );
}

localeStore.setPreference("en");
createRoot(document.getElementById("root")!).render(<Harness />);
