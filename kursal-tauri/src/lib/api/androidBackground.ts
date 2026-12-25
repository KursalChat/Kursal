export type KeepConnected = '0' | '30' | '60' | '120';

export interface KeepConnectedStrings {
  title: string;
  text: string;
  channelName: string;
  channelDescription: string;
}

declare global {
  interface Window {
    __kursalBackground?: {
      getMinutes(): number;
      setMinutes(minutes: number): void;
      setStrings(
        title: string,
        text: string,
        channelName: string,
        channelDescription: string
      ): void;
      moveToBack(): void;
    };
  }
}

function bridge() {
  return typeof window === 'undefined' ? undefined : window.__kursalBackground;
}

export function getKeepConnected(): KeepConnected | null {
  const b = bridge();
  return b ? (String(b.getMinutes()) as KeepConnected) : null;
}

export function setKeepConnected(value: KeepConnected): void {
  bridge()?.setMinutes(Number(value));
}

export function moveAppToBack(): void {
  bridge()?.moveToBack();
}

export function setKeepConnectedStrings(s: KeepConnectedStrings): void {
  bridge()?.setStrings(s.title, s.text, s.channelName, s.channelDescription);
}
