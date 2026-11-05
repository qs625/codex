"use strict";

const RESTART_RECOVERY_PROMPTS = Object.freeze({
  projectRootFanout:
    "Morpheus 客户端已完成重启。请检查当前持久化上下文，判断是否需要继续执行、重新运行必要检查、说明中断影响，或停止当前工作。",
});

module.exports = {
  RESTART_RECOVERY_PROMPTS,
};
