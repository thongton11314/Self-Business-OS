// Loads the Google Maps JavaScript API on demand (#102). Nothing calls this
// unless the organization chose Google and connected a key, so with the map off
// the browser never contacts Google.

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Google = any;

let loading: Promise<Google> | undefined;

export function loadGoogleMaps(key: string): Promise<Google> {
  const w = window as unknown as { google?: { maps?: unknown }; __bosMapsReady?: () => void };
  if (w.google?.maps) return Promise.resolve(w.google);
  loading ??= new Promise((resolve, reject) => {
    w.__bosMapsReady = () => resolve(w.google);
    const s = document.createElement("script");
    s.src = `https://maps.googleapis.com/maps/api/js?key=${encodeURIComponent(key)}&libraries=places&loading=async&callback=__bosMapsReady`;
    s.async = true;
    s.onerror = () => {
      loading = undefined;
      reject(new Error("The Google map couldn't load. Check the key on the Integrations page."));
    };
    document.head.appendChild(s);
  });
  return loading;
}
