export interface CallChannelStrings {
  incomingName: string;
  incomingDescription: string;
  ongoingName: string;
  ongoingDescription: string;
}

declare global {
  interface Window {
    __kursalCalls?: {
      setStrings(
        incomingName: string,
        incomingDescription: string,
        ongoingName: string,
        ongoingDescription: string
      ): void;
    };
  }
}

export function setCallChannelStrings(s: CallChannelStrings): void {
  if (typeof window === 'undefined') return;
  window.__kursalCalls?.setStrings(
    s.incomingName,
    s.incomingDescription,
    s.ongoingName,
    s.ongoingDescription
  );
}
