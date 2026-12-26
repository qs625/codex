// Type surface for the byte helpers shared by Electron main and the renderer.

export declare type TerminalBytes = Uint8Array;

export declare function isBytes(value: unknown): value is TerminalBytes;
export declare function allocBytes(length?: number): TerminalBytes;
export declare function toBytes(value: unknown): TerminalBytes;
export declare function fromBase64(base64: string | null | undefined): TerminalBytes;
export declare function toBase64(bytes: TerminalBytes): string;
export declare function concatBytes(chunks: TerminalBytes[], totalLength?: number): TerminalBytes;
export declare function indexOfByte(bytes: TerminalBytes, byte: number): number;
