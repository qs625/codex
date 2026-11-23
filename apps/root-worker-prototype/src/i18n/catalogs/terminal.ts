import { registerCatalog } from "../index";
export const en = {
  terminal: "Terminal", settings: "Terminal display settings",
  terminateActive: "Terminate active terminal", terminate: "Terminate process",
  confirmTerminate: "Terminate “{{title}}”?", display: "Display", reset: "Reset",
  fontFamily: "Font family", fontSize: "Font size", lineHeight: "Line height",
  liveCommands: "Live Commands", tabs: "Terminal tabs", detach: "Detach {{title}}",
  terminalIndexed: "Terminal {{index}}",
  closeTab: "Close tab (process keeps running)", newShellTerminal: "New shell terminal",
  newShell: "New shell", inWorkspace: "Terminal session is open in workspace.",
  empty: "Open a sandboxed shell or wait for a model PTY to become attachable.",
  unavailable: "Terminal session is not available.", systemMonospace: "System monospace",
  output: "Terminal-rendered command output", autoScroll: "Auto-scroll",
  autoScrollOn: "Auto-scroll on", autoScrollPaused: "Auto-scroll paused",
  earlierUnavailable: "[Earlier terminal output is unavailable.]",
  disconnected: "[Session disconnected from the runtime.]",
  exited: "[Process exited.]", exitedCode: "[Process exited with code {{code}}.]",
} as const;
export const zhCN = {
  terminal: "终端", settings: "终端显示设置",
  terminateActive: "终止当前终端", terminate: "终止进程",
  confirmTerminate: "终止“{{title}}”？", display: "显示", reset: "重置",
  fontFamily: "字体", fontSize: "字号", lineHeight: "行高",
  liveCommands: "运行中命令", tabs: "终端标签页", detach: "分离 {{title}}",
  terminalIndexed: "终端 {{index}}",
  closeTab: "关闭标签页（进程继续运行）", newShellTerminal: "新建 Shell 终端",
  newShell: "新建 Shell", inWorkspace: "终端会话已在工作区打开。",
  empty: "打开沙箱 Shell，或等待模型 PTY 可连接。",
  unavailable: "终端会话不可用。", systemMonospace: "系统等宽字体",
  output: "终端渲染的命令输出", autoScroll: "自动滚动",
  autoScrollOn: "自动滚动已开启", autoScrollPaused: "自动滚动已暂停",
  earlierUnavailable: "[较早的终端输出不可用。]",
  disconnected: "[会话与运行时的连接已断开。]",
  exited: "[进程已退出。]", exitedCode: "[进程已退出，退出码 {{code}}。]",
} satisfies Record<keyof typeof en, string>;
declare module "../index" { interface MessageNamespaces { terminal: typeof en } }
registerCatalog("terminal", en, zhCN);
