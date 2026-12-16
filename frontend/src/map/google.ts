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

/** A place picked from the Google search: where it is and what Google calls it. */
export type Found = { at: { lat: number; lng: number }; name: string; address: string; placeId?: string };
/** One line in our own suggestion list. */
export type Suggestion = { id: string; main: string; secondary: string; pick: () => Promise<Found | undefined> };

/**
 * Search with Places API (New) (#531). The legacy `places.Autocomplete` widget
 * isn't available to Google projects made after March 2025, so we ask for
 * suggestions ourselves and draw the list. One session token covers the typing
 * and the single details call, so a search bills as one session; the fields
 * stay name, address and location.
 */
export function placesSearch(g: Google) {
  const places = g.maps.places;
  let token = new places.AutocompleteSessionToken();
  return {
    async suggest(input: string): Promise<Suggestion[]> {
      const { suggestions } = await places.AutocompleteSuggestion.fetchAutocompleteSuggestions({ input, sessionToken: token, includedRegionCodes: ["us"] });
      return (suggestions as Google[])
        .map((s) => s.placePrediction)
        .filter(Boolean)
        .slice(0, 5)
        .map((p: Google, i: number) => ({
          id: String(p.placeId ?? i),
          main: String(p.mainText ?? p.text ?? ""),
          secondary: String(p.secondaryText ?? ""),
          pick: async () => {
            const place = p.toPlace();
            await place.fetchFields({ fields: ["displayName", "formattedAddress", "location"] });
            token = new places.AutocompleteSessionToken();
            const loc = place.location;
            if (!loc) return undefined;
            return { at: { lat: loc.lat(), lng: loc.lng() }, name: place.displayName ?? "", address: place.formattedAddress ?? "", placeId: p.placeId ? String(p.placeId) : undefined };
          },
        }));
    },
  };
}

const geocoded = new Map<string, { lat: number; lng: number } | undefined>();

/**
 * A saved street address as a point, with Google's Geocoding (on the key since
 * decision 0020). Answers are kept in memory until the page reloads, so each
 * address costs one request, well under the daily cap (#544). Nothing is stored
 * on the device.
 */
export async function geocode(g: Google, address: string): Promise<{ lat: number; lng: number } | undefined> {
  const key = address.trim().toLowerCase();
  if (geocoded.has(key)) return geocoded.get(key);
  const { results } = await new g.maps.Geocoder().geocode({ address, region: "us" });
  const loc = results?.[0]?.geometry?.location;
  const at = loc ? { lat: loc.lat(), lng: loc.lng() } : undefined;
  geocoded.set(key, at);
  return at;
}

/** Metres between two points (haversine). */
export function metres(a: { lat: number; lng: number }, b: { lat: number; lng: number }): number {
  const r = (d: number) => (d * Math.PI) / 180;
  const h = Math.sin(r(b.lat - a.lat) / 2) ** 2 + Math.cos(r(a.lat)) * Math.cos(r(b.lat)) * Math.sin(r(b.lng - a.lng) / 2) ** 2;
  return 2 * 6_371_000 * Math.asin(Math.sqrt(h));
}
