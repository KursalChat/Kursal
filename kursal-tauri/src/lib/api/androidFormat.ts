export type FormatAction = 'bold' | 'italic' | 'strike' | 'code' | 'spoiler' | 'link';

const ACTIONS: readonly string[] = ['bold', 'italic', 'strike', 'code', 'spoiler', 'link'];

declare global {
  interface Window {
    __kursalFormat?: {
      enable(
        bold: string,
        italic: string,
        strike: string,
        code: string,
        spoiler: string,
        link: string
      ): void;
      disable(): void;
    };
    __kursalOnFormat?: (action: string) => void;
  }
}

export function enableNativeFormatMenu(labels: Record<FormatAction, string>): void {
  window.__kursalFormat?.enable(
    labels.bold,
    labels.italic,
    labels.strike,
    labels.code,
    labels.spoiler,
    labels.link
  );
}

export function disableNativeFormatMenu(): void {
  window.__kursalFormat?.disable();
}

export function onNativeFormat(cb: (action: FormatAction) => void): () => void {
  const handler = (action: string) => {
    if (ACTIONS.includes(action)) cb(action as FormatAction);
  };
  window.__kursalOnFormat = handler;
  return () => {
    if (window.__kursalOnFormat === handler) delete window.__kursalOnFormat;
  };
}
