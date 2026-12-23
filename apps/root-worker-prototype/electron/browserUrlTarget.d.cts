// Type surface for the CJS module, so the renderer and the Electron main
// process share one Browser URL-target normalization instead of keeping two
// copies of the scheme defaulting and protocol allowlist.

export declare function browserTargetCandidate(target: string): string;

export declare function isAllowedBrowserProtocol(protocol: string): boolean;
