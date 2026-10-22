class LspFileTarget {
  constructor({
    adapter = null,
    commandSpec = null,
    enabled,
    filePath,
    languageId,
    lspStatus = null,
    reason,
    serverLabel,
    workspaceRoot,
  }) {
    this.adapter = adapter;
    this.commandSpec = commandSpec;
    this.enabled = enabled;
    this.filePath = filePath;
    this.languageId = languageId;
    this.lspStatus = lspStatus;
    this.reason = reason;
    this.serverLabel = serverLabel;
    this.workspaceRoot = workspaceRoot;
  }

  static available({
    adapter,
    commandSpec,
    filePath,
    languageId,
    serverLabel,
    workspaceRoot,
  }) {
    return new LspFileTarget({
      adapter,
      commandSpec,
      enabled: true,
      filePath,
      languageId,
      reason: null,
      serverLabel,
      workspaceRoot,
    });
  }

  static unavailable({
    filePath,
    languageId,
    lspStatus,
    reason,
    serverLabel,
    workspaceRoot,
  }) {
    return new LspFileTarget({
      enabled: false,
      filePath,
      languageId,
      lspStatus,
      reason,
      serverLabel,
      workspaceRoot,
    });
  }

  clientCacheKey() {
    return `${this.adapter.id}:${this.workspaceRoot}:${this.commandSpec.command}`;
  }

  toFileDescription(lspStatus = this.lspStatus) {
    return {
      enabled: this.enabled,
      languageId: this.languageId,
      lspStatus,
      serverLabel: this.serverLabel,
      workspaceRoot: this.workspaceRoot,
      reason: this.reason,
    };
  }

  toStatusResponse(lspStatus = this.lspStatus) {
    return {
      enabled: this.enabled,
      lspStatus,
      reason: this.reason,
      workspaceRoot: this.workspaceRoot,
    };
  }

  toDefinitionResponse(locations = []) {
    return {
      enabled: this.enabled,
      locations,
      reason: this.reason,
    };
  }
}

module.exports = {
  LspFileTarget,
};
