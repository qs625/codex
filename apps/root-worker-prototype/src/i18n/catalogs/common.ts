export const en = {
  appTitle: "Morpheus",
  settings: "Settings",
  openSettings: "Open settings",
  language: "Language",
  system: "System default",
  switched: "Application language changed to {{language}}.",
  unsaved: "Language changed. Preference not saved.",
  items_one: "{{count}} item",
  items_other: "{{count}} items",
} as const;

export const zhCN = {
  appTitle: "Morpheus",
  settings: "设置",
  openSettings: "打开设置",
  language: "语言",
  system: "跟随系统",
  switched: "应用语言已切换为{{language}}。",
  unsaved: "语言已切换，偏好未保存。",
  items_one: "{{count}} 项",
  items_other: "{{count}} 项",
} satisfies Record<keyof typeof en, string>;
