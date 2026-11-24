// Type surface for the CJS module, so the renderer can import the same pure
// normalization logic the Electron main process uses (one implementation,
// not a copy).

export declare const ARTIFACT_TOOL_NAME: string;

export declare function buildArtifactDynamicTool(): {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
};

export declare function isArtifactToolCall(request: unknown): boolean;

export declare type NormalizedArtifactSource =
  | {
      type: "inline";
      content: string;
      mimeType: string;
      language?: string;
      truncated?: boolean;
    }
  | {
      type: "url";
      url: string;
      mimeType: string;
      fallbackContent?: string;
      truncated?: boolean;
    };

export declare type NormalizedArtifact = {
  title: string;
  source: NormalizedArtifactSource;
  mimeType: string;
  content: string;
  truncated?: boolean;
};

export declare function normalizeArtifactArguments(args: unknown): {
  artifact?: NormalizedArtifact;
  error?: string;
};

export declare function buildArtifactErrorResponse(message: string): {
  success: boolean;
  contentItems: Array<{ type: string; text: string }>;
};

export declare function buildArtifactSuccessResponse(): {
  success: boolean;
  contentItems: Array<{ type: string; text: string }>;
};
