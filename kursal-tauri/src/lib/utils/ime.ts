// Keys that belong to an input method. WebKit ends the composition before the
// Enter that confirmed it, and only the 229 code still tells them apart.
export function isImeKey(e: KeyboardEvent): boolean {
  return e.isComposing || e.keyCode === 229;
}
