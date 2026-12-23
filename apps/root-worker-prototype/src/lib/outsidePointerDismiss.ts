export function shouldDismissOnOutsidePointer({
  button,
  targetIsNode,
  panelContainsTarget,
  blocked,
}: {
  button: number;
  targetIsNode: boolean;
  panelContainsTarget: boolean;
  blocked: boolean;
}) {
  return button === 0 && targetIsNode && !panelContainsTarget && !blocked;
}
